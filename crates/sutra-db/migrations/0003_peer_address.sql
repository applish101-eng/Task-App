-- Remember how each paired peer was last reached (a LAN address, a
-- Tailscale IP, or a MagicDNS name, optionally with :port) so the
-- automatic sync coordinator can reconnect without the user typing
-- the address again. Set on every successful session, both for peers
-- we connect to and for peers that connect to us (their source IP).
ALTER TABLE sync_peers ADD COLUMN last_address TEXT;
