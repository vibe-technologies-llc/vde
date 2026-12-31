use std::{future::poll_fn, pin::Pin};

use futures_core::Stream;
use zbus::{
    Connection, Message, MessageStream, block_on, export::serde::Serialize, message::Type,
    wire::DynamicType,
};

pub fn asked_by(
    client: &Connection,
    caller: &str,
    (path, interface, method): (&str, &str, &str),
    said: &(impl Serialize + DynamicType),
) -> Message {
    const NOBODY_KNOWS_THE_CALLER: &str = "org.freedesktop.DBus.Error.NameHasNoOwner";

    let call = Message::method_call(path, method)
        .interface(interface)
        .sender(caller)
        .build(said)
        .unwrap();
    let number = call.primary_header().serial_num();
    let mut heard = MessageStream::from(client);

    block_on(async {
        client.send(&call).await.unwrap();

        loop {
            let message = poll_fn(|context| Pin::new(&mut heard).poll_next(context))
                .await
                .unwrap()
                .unwrap();

            if message.message_type() == Type::MethodCall {
                client
                    .reply_error(&message.header(), NOBODY_KNOWS_THE_CALLER, &())
                    .await
                    .unwrap();
            } else if message.header().reply_serial() == Some(number) {
                return message;
            }
        }
    })
}
