use vde_core::Rect;
use vde_wm::WindowId;
use wayland_protocols::xdg::{
    dialog::v1::server::{
        xdg_dialog_v1::{self, XdgDialogV1},
        xdg_wm_dialog_v1::{self, XdgWmDialogV1},
    },
    foreign::zv2::server::{
        zxdg_exported_v2::{self, ZxdgExportedV2},
        zxdg_exporter_v2::{self, ZxdgExporterV2},
        zxdg_imported_v2::{self, ZxdgImportedV2},
        zxdg_importer_v2::{self, ZxdgImporterV2},
    },
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{
    Shell,
    manners::made_up,
    surface::{Role, SurfaceId},
};

#[derive(Debug)]
struct Exported {
    raw: ZxdgExportedV2,
    window: WindowId,
    handle: String,
}

#[derive(Debug)]
struct Imported {
    raw: ZxdgImportedV2,
    window: WindowId,
    handle: String,
    children: Vec<WindowId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ParentsKnown {
    said: Option<WindowId>,
    taken: Option<WindowId>,
}

#[derive(Debug, Default)]
pub struct Families {
    exported: Vec<Exported>,
    imported: Vec<Imported>,
    dialogs: Vec<(XdgDialogV1, WindowId)>,
}

impl Shell {
    pub(super) fn belongs_to(&mut self, child: WindowId, parent: Option<WindowId>) {
        let parent = parent.filter(|parent| self.desktop.window(*parent).is_some());
        let before = self.parents_known_of(child);

        if let Some(toplevel) = self.toplevels.get_mut(&child) {
            toplevel.parent = parent;
        }

        self.rule(child);

        if self.desktop.window(child).is_some() {
            self.desktop.belongs_to(child, parent);

            if self.parents_known_of(child) != before {
                self.is_stale = true;
                self.tell_windows();
            }
        }

        self.floats_if_it_must(child);
    }

    fn parents_known_of(&self, child: WindowId) -> ParentsKnown {
        ParentsKnown {
            said: self.toplevels.get(&child).and_then(|known| known.parent),
            taken: self.desktop.window(child).and_then(|known| known.parent),
        }
    }

    pub(super) fn area_of_the_parent(&self, child: WindowId) -> Option<Rect> {
        let parent = self.toplevels.get(&child)?.parent?;

        self.desktop
            .window(parent)
            .map(|parent| self.area_of_window(parent))
    }

    pub(super) fn is_modal(&mut self, window: WindowId, is_modal: bool) {
        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.is_modal = is_modal;
        }

        if let Some(known) = self.desktop.window_mut(window) {
            known.is_modal = is_modal;
        }

        self.floats_if_it_must(window);
    }

    fn window_made_of(&self, surface: &WlSurface) -> Option<WindowId> {
        let id = surface.data::<SurfaceId>()?;

        match self.surfaces.get(id)?.role {
            Some(Role::Toplevel { window }) => Some(window),
            _ => None,
        }
    }

    pub(super) fn family_without(&mut self, gone: WindowId) {
        self.families
            .exported
            .retain(|exported| exported.window != gone);
        self.families.dialogs.retain(|(_, window)| *window != gone);
        self.end_what_is_imported(|imported| imported.window == gone);

        for imported in &mut self.families.imported {
            imported.children.retain(|child| *child != gone);
        }
    }

    fn end_what_is_imported(&mut self, is_over: impl Fn(&Imported) -> bool) {
        let over: Vec<Imported> = self
            .families
            .imported
            .extract_if(.., |imported| is_over(imported))
            .collect();

        for imported in over {
            imported.raw.destroyed();

            for child in imported.children {
                self.belongs_to(child, None);
            }
        }
    }
}

impl Dispatch<ZxdgExporterV2, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZxdgExporterV2,
        request: zxdg_exporter_v2::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zxdg_exporter_v2::Request::ExportToplevel { id, surface } = request else {
            return;
        };
        let exported = data.init(id, ());
        let Some(window) = shell.window_made_of(&surface) else {
            raw.post_error(
                zxdg_exporter_v2::Error::InvalidSurface,
                "the surface is no window",
            );
            return;
        };
        let Some(handle) = made_up() else {
            return;
        };

        exported.handle(handle.clone());
        shell.families.exported.push(Exported {
            raw: exported,
            window,
            handle,
        });
    }
}

impl Dispatch<ZxdgExportedV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZxdgExportedV2,
        _: zxdg_exported_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZxdgExportedV2, (): &()) {
        let gone: Vec<Exported> = shell
            .families
            .exported
            .extract_if(.., |exported| exported.raw == *raw)
            .collect();

        for gone in gone {
            shell.end_what_is_imported(|imported| imported.handle == gone.handle);
        }
    }
}

impl Dispatch<ZxdgImporterV2, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZxdgImporterV2,
        request: zxdg_importer_v2::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zxdg_importer_v2::Request::ImportToplevel { id, handle } = request else {
            return;
        };
        let raw = data.init(id, ());
        let window = shell
            .families
            .exported
            .iter()
            .find(|exported| exported.handle == handle)
            .map(|exported| exported.window);

        match window {
            Some(window) => shell.families.imported.push(Imported {
                raw,
                window,
                handle,
                children: Vec::new(),
            }),
            None => raw.destroyed(),
        }
    }
}

impl Dispatch<ZxdgImportedV2, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZxdgImportedV2,
        request: zxdg_imported_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let zxdg_imported_v2::Request::SetParentOf { surface } = request else {
            return;
        };
        let Some(child) = shell.window_made_of(&surface) else {
            raw.post_error(
                zxdg_imported_v2::Error::InvalidSurface,
                "the surface is no window",
            );
            return;
        };
        let known = shell
            .families
            .imported
            .iter_mut()
            .find(|imported| imported.raw == *raw);

        if let Some(imported) = known {
            let parent = imported.window;

            imported.children.push(child);
            shell.belongs_to(child, Some(parent));
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZxdgImportedV2, (): &()) {
        let gone: Vec<Imported> = shell
            .families
            .imported
            .extract_if(.., |imported| imported.raw == *raw)
            .collect();

        for child in gone.into_iter().flat_map(|gone| gone.children) {
            shell.belongs_to(child, None);
        }
    }
}

impl Dispatch<XdgWmDialogV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgWmDialogV1,
        request: xdg_wm_dialog_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let xdg_wm_dialog_v1::Request::GetXdgDialog { id, toplevel } = request else {
            return;
        };
        let Some(&window) = toplevel.data::<WindowId>() else {
            return;
        };

        let dialog = data.init(id, window);
        let is_one_already = shell
            .families
            .dialogs
            .iter()
            .any(|(_, known)| *known == window);

        if is_one_already {
            raw.post_error(
                xdg_wm_dialog_v1::Error::AlreadyUsed,
                "the window is a dialog already",
            );
        } else {
            shell.families.dialogs.push((dialog, window));
        }
    }
}

impl Dispatch<XdgDialogV1, WindowId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &XdgDialogV1,
        request: xdg_dialog_v1::Request,
        window: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_dialog_v1::Request::SetModal => shell.is_modal(*window, true),
            xdg_dialog_v1::Request::UnsetModal => shell.is_modal(*window, false),
            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &XdgDialogV1, window: &WindowId) {
        shell.families.dialogs.retain(|(known, _)| known != raw);
        shell.is_modal(*window, false);
    }
}
