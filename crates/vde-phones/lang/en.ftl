app-name = Phones and PCs
accept = Accept
refuse = Refuse
show = Show
open = Open
cancel = Cancel
stop = Stop
reply = Reply
unnamed-device = Device
phone-notice-app = { $app } · { $device }
offer-one = { $device } wants to send { $name }
offer-many =
    { $count ->
        [one] { $device } wants to send { $count } file
       *[other] { $device } wants to send { $count } files
    }
receiving = Receiving from { $device }
receiving-progress = { $name } · { $done } of { $total }
receiving-many-progress =
    { $count ->
        [one] { $count } file · { $done } of { $total }
       *[other] { $count } files · { $done } of { $total }
    }
received-one = Received from { $device }
received-many =
    { $count ->
        [one] Received { $count } file from { $device }
       *[other] Received { $count } files from { $device }
    }
sent-to = Sent to { $device }
transfer-failed = Transfer with { $device } failed
transfer-refused = { $device } refused the files
transfer-no-room-here = Not enough free space in Downloads to receive from { $device }
transfer-no-room-here-body = Needs { $needed }, with { $free } available.
transfer-no-room-there = Not enough free space on { $device }.
transfer-not-allowed = { $device } does not allow receiving files.
transfer-declined = Declined on { $device }.
transfer-too-many = Too many transfers are running at once.
transfer-cancelled-there = Cancelled on { $device }.
transfer-unreadable = A file could not be read.
transfer-unwritable = A file could not be written. Check free disk space.
transfer-changed = A file changed while being sent.
transfer-spoilt = The connection broke and the file arrived damaged.
transfer-broken = The transfer was interrupted.
link-from = Link from { $device }
ring-title = { $device } is ringing this computer
ring-body = Sent to help you find this computer.
store-damaged-title = Saved devices could not be read
store-damaged-body = The file was damaged and moved aside. Pair your devices again.
