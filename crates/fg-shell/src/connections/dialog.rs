//! The dialog that makes a connection to a server or a cloud, or changes one. It connects before it saves, so what is
//! saved has worked once.

use super::{Error, Place, With, words};
use fg_remote::{Connection, FtpTls, Need, Secrets, Service, SshSignIn, Vendor, winfsp};
use fg_views::check_box::check_box;
use glint_core::host::ipc::Channel;
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::components::settings::CoreBackend;
use glint_views::dialogs::action_run::{Choice, Choices, Tooling};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// How to make the client ID that Google asks for, step by step.
const GOOGLE_GUIDE: &str = "https://github.com/Musiker15/GFiles/blob/main/docs/remote.md#google-drive";

/// The kinds of servers and clouds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Sftp,
    Ftp,
    WebDav,
    GoogleDrive,
    OneDrive,
    Dropbox,
}

/// How to sign in over SSH.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Password,
    KeyFile,
    Agent,
}

/// The text boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Host,
    Port,
    User,
    Password,
    KeyFile,
    Url,
    Client,
    ClientSecret,
    Folder,
    Letter,
}

impl Field {
    const ALL: [Self; 11] = [
        Self::Name,
        Self::Host,
        Self::Port,
        Self::User,
        Self::Password,
        Self::KeyFile,
        Self::Url,
        Self::Client,
        Self::ClientSecret,
        Self::Folder,
        Self::Letter,
    ];
}

/// Where an attempt stands.
enum Attempt {
    None,
    /// The connection with this id is on its way.
    Running(String),
    Failed(Error),
}

/// Where installing `WinFsp` stands.
enum Setup {
    None,
    Running(Arc<AtomicBool>),
    Failed(SharedString),
}

/// What it takes that isn't on this PC. None until it has been looked for.
type Needs = Option<Vec<Need>>;

pub(crate) struct Dialog {
    editing: Option<Connection>,
    pub(crate) kind: Kind,
    by: By,
    tls: FtpTls,
    vendor: Vendor,
    as_folder: bool,
    at_start: bool,
    pub(crate) boxes: Vec<Entity<InputState>>,
    attempt: Attempt,
    /// Everything is typed anew: what is kept of it no longer opens.
    fresh: bool,
    /// The ids that were tried here for a new connection, whose traces go unless it is saved.
    tried: Option<String>,
    needs: Needs,
    setup: Setup,
    tools: Tooling,
    _subscriptions: Vec<Subscription>,
}

/// Whether the dialog has something that helps against `error`.
pub(super) const fn helps(error: &Error) -> bool {
    matches!(
        error,
        Error::NoRclone
            | Error::NoWinFsp
            | Error::SignIn
            | Error::SignInAgain
            | Error::KeyIsGone
            | Error::AnotherServerKey(_)
            | Error::DriveTaken
            | Error::PlaceTaken(_)
            | Error::NoFolder
    )
}

#[cfg(not(test))]
use fg_remote::missing;

/// What the tests say is missing, as each PC has something else.
#[cfg(test)]
pub(crate) static MISSING: std::sync::Mutex<Vec<Need>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn missing() -> Vec<Need> {
    MISSING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Opens it for a new connection or for `editing`, which failed with `error`.
pub(super) fn open(editing: Option<Connection>, error: Option<Error>, window: &mut Window, cx: &mut App) {
    show(editing, error, window, cx);
}

/// [`open`], with the dialog for the tests.
pub(crate) fn show(
    editing: Option<Connection>,
    error: Option<Error>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Dialog> {
    let title = match &editing {
        Some(one) => t!("Edit “{name}”", name = one.name),
        None => t!("Connect to a server or cloud"),
    };
    let is_new = editing.is_none();
    let view = cx.new(|cx| Dialog::new(editing, error, window, cx));
    let first = is_new.then(|| view.read(cx).boxes[Field::Host as usize].clone());
    dialogs::show(window, cx, title, px(560.), view.clone());
    if let Some(first) = first {
        window.focus(&first.focus_handle(cx), cx);
    }
    view
}

impl Dialog {
    fn new(editing: Option<Connection>, error: Option<Error>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let core = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        let tools = Tooling::from_backend(core.map(|app| Arc::new(CoreBackend::new(app)) as Arc<_>), cx);
        let mut subscriptions = Vec::new();
        subscriptions.extend(tools.observe(cx, |_: &mut Self, cx| {
            Self::look(cx);
            cx.notify();
        }));
        let secret = |field| matches!(field, Field::Password | Field::ClientSecret);
        let texts = Texts::of(editing.as_ref());
        let boxes = Field::ALL.map(|field| {
            let text = texts.of_field(field);
            let kept = editing.is_some() && secret(field);
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(secret(field))
                    .placeholder(placeholder(field, kept))
                    .default_value(text)
            });
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.go(false, window, cx),
                    _ => {}
                },
            ));
            input
        });
        let service = editing.as_ref().map(|one| &one.service);
        let new = Self {
            kind: service.map_or(Kind::Sftp, kind_of),
            by: match service {
                Some(Service::Sftp {
                    by: SshSignIn::KeyFile(_),
                    ..
                }) => By::KeyFile,
                Some(Service::Sftp {
                    by: SshSignIn::Agent, ..
                }) => By::Agent,
                _ => By::Password,
            },
            tls: match service {
                Some(Service::Ftp { tls, .. }) => *tls,
                _ => FtpTls::default(),
            },
            vendor: match service {
                Some(Service::WebDav { vendor, .. }) => *vendor,
                _ => Vendor::default(),
            },
            as_folder: editing.as_ref().is_some_and(|one| one.place == Place::Folder),
            at_start: editing.as_ref().is_some_and(|one| one.at_start),
            boxes: boxes.into(),
            fresh: matches!(error, Some(Error::SignInAgain | Error::KeyIsGone)),
            attempt: error.map_or(Attempt::None, Attempt::Failed),
            tried: None,
            needs: None,
            setup: Setup::None,
            tools,
            editing,
            _subscriptions: subscriptions,
        };
        // Closed without being saved: nothing of the attempts stays.
        cx.on_release(Self::clear).detach();
        Self::look(cx);
        new
    }

    /// Looks for what connecting takes.
    fn look(cx: &mut Context<Self>) {
        let looking = cx.background_spawn(async { missing() });
        cx.spawn(async move |this, cx| {
            let missing = looking.await;
            this.update(cx, |this, cx| {
                this.needs = Some(missing);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stops what is on its way, and takes away what an attempt left of a connection that isn't saved.
    fn clear(&mut self, cx: &mut App) {
        if let Attempt::Running(id) = &self.attempt {
            super::stop(id, cx);
        }
        if let Setup::Running(stop) = &self.setup {
            stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(id) = self.tried.take() {
            super::forget_attempt(id, cx);
        }
    }

    fn text(&self, field: Field, cx: &App) -> String {
        self.boxes[field as usize].read(cx).value().to_string()
    }

    fn service(&self, cx: &App) -> Service {
        let text = |field| self.text(field, cx).trim().to_string();
        let port = |usual| text(Field::Port).parse().unwrap_or(usual);
        match self.kind {
            Kind::Sftp => Service::Sftp {
                host: text(Field::Host),
                port: port(22),
                user: text(Field::User),
                by: match self.by {
                    By::Password => SshSignIn::Password,
                    By::KeyFile => SshSignIn::KeyFile(text(Field::KeyFile)),
                    By::Agent => SshSignIn::Agent,
                },
            },
            Kind::Ftp => Service::Ftp {
                host: text(Field::Host),
                port: port(if self.tls == FtpTls::Implicit { 990 } else { 21 }),
                user: text(Field::User),
                tls: self.tls,
            },
            Kind::WebDav => Service::WebDav {
                url: text(Field::Url),
                vendor: self.vendor,
                user: text(Field::User),
            },
            Kind::GoogleDrive => Service::GoogleDrive {
                client: text(Field::Client),
            },
            Kind::OneDrive => Service::OneDrive,
            Kind::Dropbox => Service::Dropbox,
        }
    }

    fn place(&self, cx: &App) -> Place {
        let letter = self.text(Field::Letter, cx).trim().chars().next();
        match letter.filter(char::is_ascii_alphabetic) {
            _ if self.as_folder => Place::Folder,
            Some(letter) => Place::Drive(letter.to_ascii_uppercase()),
            None => Place::AnyDrive,
        }
    }

    /// What it is called when nobody says so.
    fn own_name(&self, cx: &App) -> String {
        match self.service(cx).host() {
            Some(host) => host.to_string(),
            None => kind_name(self.kind).to_string(),
        }
    }

    fn is_running(&self) -> bool {
        matches!(self.attempt, Attempt::Running(_))
    }

    pub(crate) fn can(&self, cx: &App) -> bool {
        // A secret that nothing is kept of must be typed.
        let is_new = self.editing.is_none() || self.fresh;
        let secret = !is_new || self.kind != Kind::GoogleDrive || !self.text(Field::ClientSecret, cx).trim().is_empty();
        let port = self.text(Field::Port, cx);
        let port = port.trim().is_empty() || port.trim().parse::<u16>().is_ok_and(|port| port > 0);
        let there = self.needs.as_ref().is_some_and(Vec::is_empty);
        !self.is_running() && there && secret && port && self.service(cx).complete()
    }

    /// Connects, and saves it once that worked. `new_key` takes the key the server shows now.
    fn go(&mut self, new_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(cx) {
            return;
        }
        let service = self.service(cx);
        let secrets = Secrets {
            password: self.text(Field::Password, cx),
            client: self.text(Field::ClientSecret, cx),
        };
        let name = Some(self.text(Field::Name, cx).trim().to_string()).filter(|name| !name.is_empty());
        let name = name.unwrap_or_else(|| self.own_name(cx));
        let id = match (&self.editing, &self.tried) {
            (Some(one), _) => one.id.clone(),
            (None, Some(id)) => id.clone(),
            (None, None) => {
                let all = super::all(cx);
                fg_remote::new_id(&name, all.iter().map(|one| one.id.as_str()))
            }
        };
        let changed = self.editing.as_ref().is_none_or(|one| one.service != service);
        let with = With {
            secrets: (changed || self.fresh || secrets != Secrets::default()).then_some(secrets),
            new_server_key: new_key,
            // One that failed before it was saved is made anew: it may have been of another kind.
            fresh: self.fresh || self.editing.is_none(),
        };
        let one = Connection {
            id: id.clone(),
            name,
            service,
            folder: self.text(Field::Folder, cx).trim().to_string(),
            place: self.place(cx),
            at_start: self.at_start,
        };
        if self.editing.is_none() {
            self.tried = Some(id.clone());
        }
        self.attempt = Attempt::Running(id.clone());
        cx.notify();
        // It may be connected as it was before.
        let leaving = super::leave(id, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let done = match leaving.await {
                Err(super::Stays::Failed(error)) => Err(error),
                _ => match cx.update(|_, cx| super::connect(one.clone(), with, cx)) {
                    Ok(connecting) => connecting.await,
                    Err(_) => return,
                },
            };
            this.update_in(cx, |this, window, cx| match done {
                Ok(place) => {
                    this.attempt = Attempt::None;
                    this.tried = None;
                    window.close_dialog(cx);
                    super::keep(one, window, cx);
                    super::open(&place, cx);
                }
                Err(Error::Stopped) => {
                    this.attempt = Attempt::None;
                    cx.notify();
                }
                Err(error) => {
                    this.fresh |= matches!(error, Error::SignInAgain | Error::KeyIsGone);
                    if matches!(error, Error::NoRclone | Error::NoWinFsp) {
                        Self::look(cx);
                    }
                    this.attempt = Attempt::Failed(error);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn install_winfsp(&mut self, cx: &mut Context<Self>) {
        let stop = Arc::new(AtomicBool::new(false));
        self.setup = Setup::Running(stop.clone());
        cx.notify();
        let installing =
            glint_core::host::async_runtime::spawn(
                async move { winfsp::install(&stop, &Channel::new(|_| Ok(()))).await },
            );
        cx.spawn(async move |this, cx| {
            let done = installing.await;
            this.update(cx, |this, cx| {
                this.setup = match done {
                    Ok(Ok(())) => Setup::None,
                    Ok(Err(error)) => Setup::Failed(words(&error)),
                    Err(error) => Setup::Failed(error.to_string().into()),
                };
                Self::look(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let options = pickers::Options::new()
            .title(t!("The file with the private key").to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_file(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                this.update_in(cx, |this, window, cx| {
                    this.boxes[Field::KeyFile as usize].update(cx, |box_, cx| box_.set_value(path, window, cx));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }
}

impl Dialog {
    /// `field` under its name.
    fn boxed(&self, field: Field, cx: &App) -> Div {
        let name = field_name(field);
        group(
            name.clone(),
            Input::new(&self.boxes[field as usize]).aria_label(name),
            cx,
        )
    }

    /// A choice under its name.
    fn choice<T: Copy + PartialEq + 'static>(
        id: &'static str,
        name: SharedString,
        value: T,
        all: Vec<Choice<T>>,
        pick: fn(&mut Self, T),
        cx: &mut Context<Self>,
    ) -> Div {
        let columns = u16::try_from(all.len()).unwrap_or(3).min(3);
        let choices = Choices::new(id, name.clone(), value)
            .options(all)
            .columns(columns)
            .on_pick(cx.listener(move |this, value, _, cx| {
                pick(this, *value);
                cx.notify();
            }));
        group(name, choices, cx)
    }

    /// What the server or the cloud is, and how to sign in to it.
    fn service_fields(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let beside = |wide: Div, narrow: Div| {
            row_start()
                .items_start()
                .gap(px(8.))
                .child(wide.flex_1().min_w_0())
                .child(narrow.w(px(96.)).flex_none())
        };
        let mut all = Vec::new();
        match self.kind {
            Kind::Sftp => {
                all.push(beside(self.boxed(Field::Host, cx), self.boxed(Field::Port, cx)));
                all.push(self.boxed(Field::User, cx));
                let ways = vec![
                    Choice::new(By::Password, t!("Password")),
                    Choice::new(By::KeyFile, t!("Key file")),
                    Choice::new(By::Agent, t!("SSH agent")),
                ];
                all.push(Self::choice(
                    "fg-connect-by",
                    t!("Sign in with"),
                    self.by,
                    ways,
                    |this, by| this.by = by,
                    cx,
                ));
                if self.by == By::KeyFile {
                    let browse = Button::new("fg-connect-key")
                        .label(t!("Browse…"))
                        .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx)));
                    all.push(self.boxed(Field::KeyFile, cx).child(row_start().child(browse)));
                }
                if self.by != By::Agent {
                    all.push(self.boxed(Field::Password, cx));
                }
            }
            Kind::Ftp => {
                all.push(beside(self.boxed(Field::Host, cx), self.boxed(Field::Port, cx)));
                all.push(self.boxed(Field::User, cx));
                all.push(self.boxed(Field::Password, cx));
                let ways = vec![
                    Choice::new(FtpTls::Explicit, t!("Encrypted (TLS)")),
                    Choice::new(FtpTls::Implicit, t!("Encrypted from the start")),
                    Choice::new(FtpTls::None, t!("Not encrypted")),
                ];
                all.push(Self::choice(
                    "fg-connect-tls",
                    t!("Encryption"),
                    self.tls,
                    ways,
                    |this, tls| this.tls = tls,
                    cx,
                ));
            }
            Kind::WebDav => {
                let vendors = vec![
                    Choice::new(Vendor::Nextcloud, "Nextcloud"),
                    Choice::new(Vendor::Owncloud, "ownCloud"),
                    Choice::new(Vendor::Other, t!("Another server")),
                ];
                all.push(Self::choice(
                    "fg-connect-vendor",
                    t!("Server"),
                    self.vendor,
                    vendors,
                    |this, vendor| this.vendor = vendor,
                    cx,
                ));
                all.push(self.boxed(Field::Url, cx));
                all.push(self.boxed(Field::User, cx));
                all.push(self.boxed(Field::Password, cx));
            }
            Kind::GoogleDrive => {
                let says = t!(
                    "Google wants everyone to connect with a client ID of their own. Making one is free and takes about ten minutes."
                );
                let guide = Button::new("fg-connect-guide")
                    .link()
                    .icon(IconName::ExternalLink)
                    .label(t!("How to make one"))
                    .on_click(|_, _, cx| cx.open_url(GOOGLE_GUIDE));
                all.push(col().gap(px(4.)).child(note(says, cx)).child(row_start().child(guide)));
                all.push(self.boxed(Field::Client, cx));
                all.push(self.boxed(Field::ClientSecret, cx));
            }
            Kind::OneDrive | Kind::Dropbox => {}
        }
        if let Some(says) = self.warning(cx) {
            all.push(says);
        }
        all
    }

    /// What to know about where the password goes.
    fn warning(&self, cx: &App) -> Option<Div> {
        let url = self.text(Field::Url, cx).trim().to_lowercase();
        let bare = match self.kind {
            Kind::Ftp => self.tls == FtpTls::None,
            Kind::WebDav => url.starts_with("http://"),
            Kind::GoogleDrive | Kind::OneDrive | Kind::Dropbox => {
                return Some(note(
                    t!("Your browser opens to sign in. GFiles never sees your password there."),
                    cx,
                ));
            }
            Kind::Sftp => false,
        };
        bare.then(|| {
            warning_line(
                t!("Without encryption, anyone on the way can read your password and your files. Use this only in your own network."),
                cx,
            )
        })
    }

    /// What must be installed first, with the buttons that do it.
    fn needs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let needs = self.needs.clone().unwrap_or_default();
        let mut all = Vec::new();
        if needs.contains(&Need::Rclone) {
            all.extend(self.tools.card(
                "rclone",
                t!("GFiles reaches servers and clouds with rclone"),
                IconName::PlugZap,
                cx,
            ));
        }
        if needs.contains(&Need::WinFsp) {
            all.push(self.winfsp_card(cx));
        }
        all
    }

    fn winfsp_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let why =
            t!("WinFsp lets Windows show a server as a drive. It is a driver, so Windows asks for an administrator.");
        let running = matches!(self.setup, Setup::Running(_));
        let install = Button::new("fg-connect-winfsp")
            .primary()
            .icon(IconName::Download)
            .label(t!("Install {name}", name = "WinFsp"))
            .loading(running)
            .disabled(running)
            .on_click(cx.listener(|this, _, _, cx| this.install_winfsp(cx)));
        let page = Button::new("fg-connect-winfsp-page")
            .link()
            .icon(IconName::ExternalLink)
            .label("github.com/winfsp/winfsp")
            .on_click(|_, _, cx| cx.open_url(winfsp::PAGE));
        col()
            .id("fg-connect-needs-winfsp")
            .role(Role::Group)
            .aria_label(why.clone())
            .test_support()
            .m(space(3.))
            .gap(px(8.))
            .px(space(4.))
            .py(space(3.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.primary.opacity(0.05))
            .child(div().child(why))
            // Its licence asks for these words, and for the way to its page.
            .child(note(winfsp::NOTICE, cx))
            .children(match &self.setup {
                Setup::Failed(why) => Some(warning_line(why.clone(), cx)),
                _ => None,
            })
            .child(row_start().gap(px(8.)).child(install).child(page))
            .into_any_element()
    }

    /// How the attempt stands.
    fn standing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &self.attempt {
            // The cards say what is missing.
            Attempt::None | Attempt::Failed(Error::NoRclone | Error::NoWinFsp) => None,
            Attempt::Running(_) => {
                let says = if self.service(cx).in_browser() {
                    t!("Waiting for you to sign in in the browser…")
                } else {
                    t!("Connecting…")
                };
                let stop = Button::new("fg-connect-stop")
                    .small()
                    .label(t!("Stop"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Attempt::Running(id) = &this.attempt {
                            super::stop(id, cx);
                        }
                    }));
                let line = row_start()
                    .id("fg-connect-running")
                    .role(Role::Status)
                    .aria_label(says.clone())
                    .test_support()
                    .gap(px(8.))
                    .child(Spinner::new())
                    .child(div().flex_1().min_w_0().child(says))
                    .child(stop);
                Some(line.into_any_element())
            }
            Attempt::Failed(error) => {
                let says = words(error);
                let accept = matches!(error, Error::AnotherServerKey(_)).then(|| {
                    let accept = Button::new("fg-connect-accept")
                        .danger()
                        .label(t!("Accept the new key"))
                        .on_click(cx.listener(|this, _, window, cx| this.go(true, window, cx)));
                    row_start().child(accept)
                });
                let line = col()
                    .id("fg-connect-failed")
                    .role(Role::Alert)
                    .aria_label(says.clone())
                    .test_support()
                    .gap(px(8.))
                    .child(warning_line(says, cx))
                    .children(accept);
                Some(line.into_any_element())
            }
        }
    }
}

/// The texts of a connection, for the boxes.
#[derive(Default)]
struct Texts(Vec<(Field, String)>);

impl Texts {
    fn of(one: Option<&Connection>) -> Self {
        let Some(one) = one else { return Self::default() };
        let mut all = vec![(Field::Name, one.name.clone()), (Field::Folder, one.folder.clone())];
        if let Place::Drive(letter) = one.place {
            all.push((Field::Letter, letter.into()));
        }
        match &one.service {
            Service::Sftp { host, port, user, by } => {
                all.extend([
                    (Field::Host, host.clone()),
                    (Field::Port, port.to_string()),
                    (Field::User, user.clone()),
                ]);
                if let SshSignIn::KeyFile(file) = by {
                    all.push((Field::KeyFile, file.clone()));
                }
            }
            Service::Ftp { host, port, user, .. } => all.extend([
                (Field::Host, host.clone()),
                (Field::Port, port.to_string()),
                (Field::User, user.clone()),
            ]),
            Service::WebDav { url, user, .. } => all.extend([(Field::Url, url.clone()), (Field::User, user.clone())]),
            Service::GoogleDrive { client } => all.push((Field::Client, client.clone())),
            Service::OneDrive | Service::Dropbox => {}
        }
        Self(all)
    }

    fn of_field(&self, field: Field) -> String {
        let found = self.0.iter().find(|(own, _)| *own == field);
        found.map(|(_, text)| text.clone()).unwrap_or_default()
    }
}

const fn kind_of(service: &Service) -> Kind {
    match service {
        Service::Sftp { .. } => Kind::Sftp,
        Service::Ftp { .. } => Kind::Ftp,
        Service::WebDav { .. } => Kind::WebDav,
        Service::GoogleDrive { .. } => Kind::GoogleDrive,
        Service::OneDrive => Kind::OneDrive,
        Service::Dropbox => Kind::Dropbox,
    }
}

const fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Sftp => "SFTP",
        Kind::Ftp => "FTP",
        Kind::WebDav => "WebDAV",
        Kind::GoogleDrive => "Google Drive",
        Kind::OneDrive => "OneDrive",
        Kind::Dropbox => "Dropbox",
    }
}

fn field_name(field: Field) -> SharedString {
    match field {
        Field::Name => t!("Name"),
        Field::Host => t!("Server"),
        // For translators: the number of the port a server answers on.
        Field::Port => t!("Port"),
        Field::User => t!("User name"),
        Field::Password => t!("Password"),
        Field::KeyFile => t!("Key file"),
        Field::Url => t!("Address"),
        Field::Client => t!("Client ID"),
        Field::ClientSecret => t!("Client secret"),
        Field::Folder => t!("Folder on the server"),
        Field::Letter => t!("Drive letter"),
    }
}

fn placeholder(field: Field, kept: bool) -> SharedString {
    match field {
        Field::Password | Field::ClientSecret if kept => t!("Saved. Type to change it"),
        Field::Host => "nas.example.com".into(),
        Field::Url => "https://cloud.example.com".into(),
        Field::Folder => t!("Empty for the first one"),
        Field::Letter => t!("Any that is free"),
        _ => SharedString::default(),
    }
}

fn note(says: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme::tokens(cx);
    div()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(says.into())
}

fn warning_line(says: SharedString, cx: &App) -> Div {
    let t = theme::tokens(cx);
    row_start()
        .items_start()
        .gap(px(6.))
        .text_size(theme::size::XS)
        .child(
            div()
                .flex_none()
                .mt(px(1.))
                .child(icon(IconName::TriangleAlert).size_3p5().text_color(t.destructive)),
        )
        .child(div().flex_1().min_w_0().child(says))
}

/// `inner` under its name.
fn group(name: SharedString, inner: impl IntoElement, cx: &App) -> Div {
    let t = theme::tokens(cx);
    col()
        .gap(px(4.))
        .child(
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(name),
        )
        .child(inner)
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can(cx);
        main_action(cx, can, |this, window, cx| this.go(false, window, cx));
        let kinds = [
            Kind::Sftp,
            Kind::Ftp,
            Kind::WebDav,
            Kind::GoogleDrive,
            Kind::OneDrive,
            Kind::Dropbox,
        ];
        // What a saved one is stays: another kind is another connection.
        let kinds = self.editing.is_none().then(|| {
            let all = kinds.map(|kind| Choice::new(kind, kind_name(kind))).into();
            Self::choice(
                "fg-connect-kind",
                t!("Connect to"),
                self.kind,
                all,
                |this, kind| {
                    this.kind = kind;
                    this.attempt = Attempt::None;
                },
                cx,
            )
        });
        let places = vec![
            Choice::new(false, t!("As a drive")),
            Choice::new(true, t!("As a folder")),
        ];
        let place = Self::choice(
            "fg-connect-place",
            t!("Show it"),
            self.as_folder,
            places,
            |this, as_folder| this.as_folder = as_folder,
            cx,
        );
        let letter = (!self.as_folder).then(|| self.boxed(Field::Letter, cx));
        let folder_note = self
            .as_folder
            .then(|| note(t!("In the folder “GFiles” in your user folder."), cx));
        let fields = self.service_fields(cx);
        let go = if self.editing.is_some() {
            t!("Save and connect")
        } else {
            t!("Connect")
        };
        let body = col()
            .px(px(3.))
            .pb(px(3.))
            .gap(px(12.))
            .children(kinds)
            .children(self.needs(cx))
            .children(fields)
            .child(self.boxed(Field::Folder, cx))
            .child(self.boxed(Field::Name, cx))
            .child(place)
            .children(letter)
            .children(folder_note)
            .child(
                check_box("fg-connect-start")
                    .label(t!("Connect when GFiles starts"))
                    .checked(self.at_start)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.at_start = *on;
                        cx.notify();
                    })),
            );
        col()
            .id("fg-connect")
            .role(Role::Group)
            .aria_label(t!("Connect to a server or cloud"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                div()
                    .id("fg-connect-body")
                    .max_h(rems(32.))
                    // Room for the ring around the box that has the keyboard, outside the dialog's own margins.
                    .mx(px(-3.))
                    .overflow_y_scrollbar()
                    .child(body),
            )
            .children(self.standing(cx))
            .child(last_line([
                cancel_button("fg-connect-cancel"),
                Button::new("fg-connect-go")
                    .primary()
                    .label(go)
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(false, window, cx))),
            ]))
    }
}
