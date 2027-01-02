set -eu

useradd --no-create-home --non-unique --uid "$1" person
useradd --no-create-home --uid 2000 anna
groupadd operators

cat > /etc/cups/cups-files.conf <<'FILES'
SystemGroup root operators
PeerCred on
AccessLog /var/log/cups/access_log
ErrorLog /var/log/cups/error_log
PageLog /var/log/cups/page_log
FILES

sed -i -e '/^Listen/d' -e '/^LogLevel/d' /etc/cups/cupsd.conf
sed -i -e '1i Listen /door/s\nListen /run/cups/cups.sock\nListen 127.0.0.1:6310\nLogLevel debug' /etc/cups/cupsd.conf

sed -i -e 's/^hosts:.*/hosts: files mdns4_minimal [NOTFOUND=return] dns/' /etc/nsswitch.conf

ip link add wire0 type veth peer name wire1
ip address add 10.77.0.1/24 dev wire0
ip link set wire0 up
ip link set wire1 up

dbus-daemon --system --fork
avahi-daemon --daemonize --no-drop-root --no-chroot
ippeveprinter -p 8631 -2 -l 'By the window' -s 10,5 -d /tmp 'Study Printer' > /tmp/printer.log 2>&1 &

while true; do
    cupsd -f || true
    sleep 2
done
