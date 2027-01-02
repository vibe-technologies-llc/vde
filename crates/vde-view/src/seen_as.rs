use vde_toolkit::{BarButton, Element, Leads, widgets::Icon};

pub fn plain_button<M>(icon: Option<Icon>, text: String, means: M) -> Element<M> {
    Element::BarButton(BarButton {
        icon,
        swatch: None,
        text,
        is_chosen: false,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means: Some(means),
        menu: None,
    })
}
