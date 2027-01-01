# Stage 6n: the network

## 1. Devices on the network

- **Network** in the sidebar begins with **Devices on the network**. It opens a page with everything Windows finds, in groups:
  computers, media devices, storage, printers, scanners, multifunction devices, cameras, displays, network infrastructure and
  others. A device that is several things is in each of those groups, as in File Explorer.
- Windows answers bit by bit. The first devices come after about two seconds, and it is done after half a minute. The page shows
  each one as it comes and says that it is still looking.
- A device that says several times that it is there, as routers do, is shown once. File Explorer shows each of them.
- A click on a computer opens its shared folders. A device with a page of its own opens that in the browser. The address comes
  from the device, so only `http` and `https` are opened. A device with neither, such as most TVs, can't be clicked.
- A router that shares folders calls itself by its address as a computer. It gets the name it has as a router.
- Computers that were found are in the sidebar below the network drives, and open there into their shares.
- GFiles looks when the page is opened, unless it did in the last minute, and when you ask for it. It never looks by itself.
- The search box filters the devices by name and address.
- If nothing is found, the page says that network discovery has to be on, and opens Windows' network settings.

To look at by hand:

- [ ] Compare the page with **Network** in File Explorer.
- [ ] Open a computer, also one that asks for a user name and a password.
- [ ] Open a printer and a router.
- [ ] Turn network discovery off and search again.
- [ ] Go through the page with `Tab` and open a device with `Enter`.
- [ ] Right-click a computer and open it in a new tab.
- [ ] Two panes side by side, both with this page.

## 2. WSL

- **WSL** in the sidebar has every distribution, now with `docker-desktop`. `docker-desktop-data`, which older versions of Docker
  Desktop made for their images, stays out, as there is nothing in it to open.

- [ ] Open `docker-desktop` while Docker Desktop runs, and while it doesn't.

## 3. Tried on 1 January 2027

- In a home network with a router, a repeater, a printer and two TVs, the page had every device of File Explorer's **Network**.
  The router shares folders and asked for a user name and a password, as it does in Windows.
- `docker-desktop` opened while Docker Desktop ran. The search box filtered the devices.
- Not tried: another PC with shares, network discovery turned off.

## 4. Known gaps

- Devices can't be installed or removed here, as they can in File Explorer's right-click menu.
- Some devices give an address that holds only on the cable they are on. A browser may not open that.
