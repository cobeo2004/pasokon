#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
	echo "Run this script as root." >&2
	exit 1
fi

BRIDGE=pasokon-desk
EDGE=pasokon-edge
CHAIN=PASOKON-DESK

# Docker's nftables backend does not use the DOCKER-USER chain.
if grep -Eqs '"firewall-backend"[[:space:]]*:[[:space:]]*"nftables"' /etc/docker/daemon.json; then
	echo "This script needs Docker's iptables firewall, but daemon.json selects nftables." >&2
	exit 1
fi

# Create or empty our own chain.
iptables -N "$CHAIN" 2>/dev/null || iptables -F "$CHAIN"

# Replies pass; private and link-local destinations and Azure's host address drop.
iptables -A "$CHAIN" -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
for net in 169.254.0.0/16 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 100.64.0.0/10 168.63.129.16; do
	iptables -A "$CHAIN" -d "$net" -j DROP
done

# One jump from DOCKER-USER for desktop traffic.
iptables -N DOCKER-USER 2>/dev/null || true
while [ "$(iptables -S DOCKER-USER | grep -c -- "-i $BRIDGE -j $CHAIN" || true)" -gt 1 ]; do
	iptables -D DOCKER-USER -i "$BRIDGE" -j "$CHAIN"
done
if ! iptables -C DOCKER-USER -i "$BRIDGE" -j "$CHAIN" 2>/dev/null; then
	iptables -I DOCKER-USER 1 -i "$BRIDGE" -j "$CHAIN"
fi

# Drop new connections from the desktop to services on this VM. The desktop is on
# both networks, and an internal network still has an address on the VM.
for bridge in "$BRIDGE" "$EDGE"; do
	while iptables -C INPUT -i "$bridge" -m conntrack --ctstate NEW -j DROP 2>/dev/null; do
		iptables -D INPUT -i "$bridge" -m conntrack --ctstate NEW -j DROP
	done
	iptables -I INPUT 1 -i "$bridge" -m conntrack --ctstate NEW -j DROP
done

echo "Firewall rules are in place for $BRIDGE and $EDGE."
