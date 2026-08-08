# masqtool

A menu-driven, database-backed administration tool for Linux IP masquerade
tables, written in 1996 by Travis Melhiser, an original Linux kernel
contributor and participant.

IP masquerading was the Linux kernel's early many-to-one address translation
feature, the ancestor of what is now universally called NAT. At the time,
masquerade rules were managed by hand with `ipfwadm` on each gateway.
masqtool replaced that with a curses menu interface backed by an mSQL
database, so rules could be stored, edited, and reapplied instead of retyped.

## Components

- `masqtool` - the menu-driven client. Inserts, removes, and updates
  masquerade table entries stored in mSQL.
- `masqd` - a small daemon that listens for update requests, allowing every
  masquerading gateway on a network to be administered from one central site.
  Access is controlled by `/etc/masqdhosts`.

## History

Version 1.1 was released on 12 August 1996 and distributed through
sunsite.unc.edu (the primary Linux software archive of the era, later
MetaLab, now ibiblio), with ftp.cc.gatech.edu as the alternate site.

This repository is an import of that original source, with the 1996 release
artifacts (the distribution tarball and its Linux Software Map `.lsm` entry)
preserved under [Releases](../../releases).

## Building

Requires mSQL (Mini SQL) libraries and headers. See `INSTALL` for the
original build and setup instructions.
