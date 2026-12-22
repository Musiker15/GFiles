
#[gpui_kit::test]
fn what_is_shown_and_what_windows_keeps_names_this_app(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _visual = open(cx, &disk(), "C:\\x");
    assert_eq!(glint_kit::t!("Quit Glint"), "Quit GFiles");
    assert_eq!(glint_model::i18n::app_name(), NAME);
}
