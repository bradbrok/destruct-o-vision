Destruct-O-Vision @VERSION@
A modular video synthesizer that emulates analog video.

INSTALL
Drag Destruct-O-Vision into Applications.

GETTING STARTED
Open File > Demo patches to try a patch. Press Tab to search for a module
and Enter to add it. Double-click an empty rail to add at that spot.
Drag between jacks to patch. Hover a jack to trace its cables. Press C
to dim cables, M to hide or show the sidebar, and F1 for shortcuts.
Double-click a module title to focus it. Press F to fit the whole rack.
Your patches, snapshots and modules live in Documents/Destruct-O-Vision.

SCAN PROCESSOR
Try File > Demo patches > Scan Processor. Stop Hill's Rate at zero and
turn Relief through zero to invert the terrain. Patch Contour's Bands to
Z to blank alternate levels. For stronger deflection, try Wobbulator and
sweep Yoke's Coil freq with Ringing turned up.

SOUND AND MIDI
Audio In asks for microphone access the first time; click its top row to
pick any input and channel. MIDI Notes and MIDI CC listen to every MIDI
device, including ones plugged in later.

MOVIES
Drop movie files onto the rack to play them, or click a Movie module's top
row to choose a file. Click its picture to set In and Out to the frame and
to cut the movie into splices; Organize and Next pick the splice that plays.
Patches remember where the file is, so keep movies where they were when you
saved.

TEMPO
The tempo bar at the top right sets the tempo (drag, type or Tap) and shows
the beat. Choose Ableton Link to share tempo and beat with Live (turn Link on
in Live's settings), or MIDI clock to follow any device's clock (in Live,
turn Sync on for a MIDI output, such as the IAC Driver). The first time you
choose Link, macOS asks to let Destruct-O-Vision use the local network.

RECORDING
Output > Record movie (Cmd+R) records the output window, as it shows, to a
movie in Documents/Destruct-O-Vision/captures while you play. Cmd+R again
stops it. H.264 makes a small MP4; ProRes keeps every scan line for editing.

PICTURE SIZE
The Raster menu sets the picture's size: NTSC or PAL, or sizes for screens,
horizontal, vertical (1080x1920 for Reels, TikTok and Shorts), square and
4:5, at the frame rate you pick, or any size you type. Movies and snapshots
come out at that size. On any size, the Encoder, VCR and TV carry NTSC
scaled to the picture, in color.

PICTURE TUBE
Output shows the picture clean. Put a CRT in its place to see it on a picture
tube: scan lines, phosphor mask, glow and curved glass. With Scan on Beam, a
display at 120 Hz (100 Hz for PAL) shows each field drawn top to bottom. Try
the Magnet, then Degauss.

EXAMPLE MODULES
Copy the folders in "Example Modules" into Documents/Destruct-O-Vision/modules
(Modules > Open modules folder). They load right away:
  example.starter   three effects (Line Tear, Bleed, Ghosts), with panel art
                    for Line Tear
  example.skins     panel art that restyles the built-in Folder and Mixer

WRITE YOUR OWN
Modules > New module... writes a starter module into the modules folder. Open
it in any text editor: it reloads every time you save, and the Modules menu
shows any errors. Panel art is an SVG named for the module, such as
panels/dov.vco.svg.

Free software under the GNU General Public License v3 or later (LICENSE.txt).
Source, issues and new releases: https://github.com/bradbrok/destruct-o-vision
