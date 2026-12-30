# Licences

## OpenTabula itself
GNU General Public License, version 3 or (at your option) any later version
(SPDX: `GPL-3.0-or-later`). See [LICENSE](../LICENSE). Contributions are accepted
under the same licence. The third-party material below keeps its own licences; all
of it is compatible with the GPL (MIT, Apache-2.0, CC BY 4.0 data, permissive fonts).
Source files do not yet carry per-file headers.

# Third-party material

## Lua 5.4.8
MIT licence. See [firmware/lib/lua/README.md](../firmware/lib/lua/README.md).

## Weather code
The C++ firmware's Open-Meteo parser and the weather and clothing icons are adapted from
[mofosyne/crosspoint-reader](https://github.com/mofosyne/crosspoint-reader)
(MIT, Copyright (c) 2025 CrossPoint Reader organization).

## Weather data
[Open-Meteo](https://open-meteo.com/), CC BY 4.0 data; free API for non-commercial use.

## Fire danger, air quality and bin days
Fire danger ratings and fire bans, when a scene shows them, come from the feeds of the
[Country Fire Authority](https://www.cfa.vic.gov.au/rss-feeds), Victoria ([CC BY 3.0 AU](https://data.gov.au/data/dataset/afaf5309-2ec9-4f74-8676-11921689132d)
as listed on data.gov.au; the CFA asks that its text is not changed, so the ratings are shown in its words). Air
quality: Open-Meteo, CC BY 4.0, from the Copernicus Atmosphere Monitoring Service. Bin days:
[Bin Days](https://bindays.au), which states no licence for them.

## Board schematic
`docs/boards/seeed-ee04/schematic-v1.2.pdf`: "XIAO ePaper Display Board EE04", Rev v1.2, by
[Seeed Studio](https://wiki.seeedstudio.com/epaper_ee04/), unchanged. CC BY-SA 4.0, as its title blocks
say (https://creativecommons.org/licenses/by-sa/4.0/). A document beside the code, not part of the firmware.

## Places and map (website only)

The helper page's location search uses places from [GeoNames](https://www.geonames.org/),
licensed CC BY 4.0, fetched when the website is built (`tools/places.py`). Its map
(`site/world.svg`) is made from [Natural Earth](https://www.naturalearthdata.com/) 1:110m
land, which is public domain. The firmware
carries a cut-down copy of each for its own location picker: the capital and largest cities per
country, and a coarse outline (`tools/places.py --device`, in `firmware/web/`).

`firmware/web/zones.json`, the main place of each time zone, is made from the
[IANA time zone database](https://www.iana.org/time-zones), which is public domain (`tools/zones.py`).

## QR code encoder

Espressif's `qrcode` component (Apache-2.0 according to its header), linked from
the prebuilt libraries of the Arduino ESP32 framework. No source is copied here.

## DejaVu fonts (rasterised into `firmware/lib/core/src/fonts_data.cpp`)

```
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: DejaVu fonts
Upstream-Author: Stepan Roh <src@users.sourceforge.net> (original author),
                  see /usr/share/doc/fonts-dejavu-core/AUTHORS for full list
Source: https://dejavu-fonts.github.io/

Files: *
Copyright: Copyright (c) 2003 by Bitstream, Inc. All Rights Reserved. 
 Bitstream Vera is a trademark of Bitstream, Inc.
 DejaVu changes are in public domain.
License: bitstream-vera
 Permission is hereby granted, free of charge, to any person obtaining a copy
 of the fonts accompanying this license ("Fonts") and associated
 documentation files (the "Font Software"), to reproduce and distribute the
 Font Software, including without limitation the rights to use, copy, merge,
 publish, distribute, and/or sell copies of the Font Software, and to permit
 persons to whom the Font Software is furnished to do so, subject to the
 following conditions:
 .
 The above copyright and trademark notices and this permission notice shall
 be included in all copies of one or more of the Font Software typefaces.
 .
 The Font Software may be modified, altered, or added to, and in particular
 the designs of glyphs or characters in the Fonts may be modified and
 additional glyphs or characters may be added to the Fonts, only if the fonts
 are renamed to names not containing either the words "Bitstream" or the word
 "Vera".
 .
 This License becomes null and void to the extent applicable to Fonts or Font
 Software that has been modified and is distributed under the "Bitstream
 Vera" names.
 .
 The Font Software may be sold as part of a larger software package but no
 copy of one or more of the Font Software typefaces may be sold by itself.
 .
 THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
 OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF MERCHANTABILITY,
 FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF COPYRIGHT, PATENT,
 TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL BITSTREAM OR THE GNOME
 FOUNDATION BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, INCLUDING
 ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL DAMAGES,
 WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF
 THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM OTHER DEALINGS IN THE
 FONT SOFTWARE.
 .
 Except as contained in this notice, the names of Gnome, the Gnome
 Foundation, and Bitstream Inc., shall not be used in advertising or
 otherwise to promote the sale, use or other dealings in this Font Software
 without prior written authorization from the Gnome Foundation or Bitstream
 Inc., respectively. For further information, contact: fonts at gnome dot
 org.
```
