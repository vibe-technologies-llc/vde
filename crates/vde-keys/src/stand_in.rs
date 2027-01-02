use kbvm::xkb::{
    Context,
    diagnostic::{Diagnostic, DiagnosticHandler, DiagnosticKind},
    rmlvo::Group,
};

struct Silent;

impl DiagnosticHandler for Silent {
    fn filter(&self, _: DiagnosticKind, _: bool) -> bool {
        false
    }

    fn handle(&mut self, _: Diagnostic) {}
}

pub fn keymap(layout: &str) -> Vec<u8> {
    let group = Group {
        layout,
        variant: "",
    };
    let context = Context::default();

    let keymap = context.keymap_from_names(Silent, None, None, Some(&[group]), None);

    keymap.format().to_string().into_bytes()
}
