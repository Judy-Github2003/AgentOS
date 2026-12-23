#!/bin/sh
set -eu
export DEBIAN_FRONTEND=noninteractive LC_ALL=C
repo=/usr/share/agentos/offline-repo
install -d "$repo/pool"
install -m 644 /input/pool/*.deb "$repo/pool/"
install -m 644 /input/Packages.gz "$repo/"
install -m 644 /input/InRelease /usr/share/agentos/debian.InRelease
rm -f /etc/apt/sources.list.d/debian.sources
printf 'deb [trusted=yes] file:%s ./\n' "$repo" >/etc/apt/sources.list
apt-get -qq -o APT::Update::Error-Mode=any update
apt-get -yq --no-install-recommends install python3 ca-certificates
test -z "$(dpkg --audit)"
useradd --create-home --shell /bin/sh agentos
install -d -o agentos -g agentos -m 0700 /var/lib/agentos
install -d -m 0700 /var/backups/agentos
install -d /opt/agentos/releases/0.1.0 /opt/agentos/p1 /usr/lib/python3/dist-packages/agentos_p1
install -m 755 /bin-input/agentos-core /opt/agentos/releases/0.1.0/
install -m 755 /bin-input/agentos-business-runtime /opt/agentos/p1/
install -m 644 /src/sdk/python/agentos_p1/__init__.py /usr/lib/python3/dist-packages/agentos_p1/
install -m 755 /bin-input/agentos-release /usr/local/sbin/agentos-release
ln -s releases/0.1.0 /opt/agentos/current
printf 'AgentOS Core Lab\n' > /etc/agentos-install
printf '[user]\ndefault=agentos\n[boot]\nsystemd=false\n[interop]\nappendWindowsPath=false\n' > /etc/wsl.conf
dpkg-query -W -f='${Package}\t${Version}\t${Architecture}\n' > /usr/share/agentos/packages.tsv
runuser -u agentos -- python3 -c 'from agentos_p1 import Client
with Client("/opt/agentos/current/agentos-core") as c:
    h=c.call("runtime.health"); assert h["journal"]=="ok" and h["version"]=="0.1.0"; print(h)'
ldd /opt/agentos/p1/agentos-business-runtime >/tmp/p1-ldd
! grep -q 'not found' /tmp/p1-ldd || exit 1
rm /tmp/p1-ldd
