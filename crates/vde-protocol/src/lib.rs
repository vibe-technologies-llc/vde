mod pointers;

pub use crate::pointers::names_of_a_pointer;

const _: &[u8] = include_bytes!("../protocols/vde-shell-v1.xml");
const _: &[u8] = include_bytes!("../protocols/vde-x11-v1.xml");
const _: &[u8] = include_bytes!("../protocols/xdg-session-management-v1.xml");

#[cfg(feature = "client")]
pub mod client {
    use wayland_client::{self, protocol::*};
    use wayland_protocols::{
        ext::{image_capture_source::v1::client::*, image_copy_capture::v1::client::*},
        xdg::shell::client::*,
    };

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        use wayland_protocols::{
            ext::{
                image_capture_source::v1::client::__interfaces::*,
                image_copy_capture::v1::client::__interfaces::*,
            },
            xdg::shell::client::__interfaces::*,
        };

        wayland_scanner::generate_interfaces!("protocols/vde-shell-v1.xml");
    }

    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocols/vde-shell-v1.xml");
}

#[cfg(feature = "server")]
pub mod server {
    use wayland_protocols::{
        ext::{image_capture_source::v1::server::*, image_copy_capture::v1::server::*},
        xdg::shell::server::*,
    };
    use wayland_server::{self, protocol::*};

    pub mod __interfaces {
        use wayland_protocols::{
            ext::{
                image_capture_source::v1::server::__interfaces::*,
                image_copy_capture::v1::server::__interfaces::*,
            },
            xdg::shell::server::__interfaces::*,
        };
        use wayland_server::protocol::__interfaces::*;

        wayland_scanner::generate_interfaces!("protocols/vde-shell-v1.xml");
    }

    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("protocols/vde-shell-v1.xml");
}

pub mod x11 {
    #[cfg(feature = "client")]
    pub mod client {
        use wayland_client::{self, protocol::*};

        pub mod __interfaces {
            use wayland_client::protocol::__interfaces::*;

            wayland_scanner::generate_interfaces!("protocols/vde-x11-v1.xml");
        }

        use self::__interfaces::*;

        wayland_scanner::generate_client_code!("protocols/vde-x11-v1.xml");
    }

    #[cfg(feature = "server")]
    pub mod server {
        use wayland_server::{self, protocol::*};

        pub mod __interfaces {
            use wayland_server::protocol::__interfaces::*;

            wayland_scanner::generate_interfaces!("protocols/vde-x11-v1.xml");
        }

        use self::__interfaces::*;

        wayland_scanner::generate_server_code!("protocols/vde-x11-v1.xml");
    }
}

pub mod session_management {
    #[cfg(feature = "client")]
    pub mod client {
        use wayland_client;
        use wayland_protocols::xdg::shell::client::*;

        pub mod __interfaces {
            use wayland_protocols::xdg::shell::client::__interfaces::*;

            wayland_scanner::generate_interfaces!("protocols/xdg-session-management-v1.xml");
        }

        use self::__interfaces::*;

        wayland_scanner::generate_client_code!("protocols/xdg-session-management-v1.xml");
    }

    #[cfg(feature = "server")]
    pub mod server {
        use wayland_protocols::xdg::shell::server::*;
        use wayland_server;

        pub mod __interfaces {
            use wayland_protocols::xdg::shell::server::__interfaces::*;

            wayland_scanner::generate_interfaces!("protocols/xdg-session-management-v1.xml");
        }

        use self::__interfaces::*;

        wayland_scanner::generate_server_code!("protocols/xdg-session-management-v1.xml");
    }
}
