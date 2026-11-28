# E1 : aperçu vidéo par `champ://` (Tauri 2, WebKitGTK)

Voir la note : `docs/essais/E1-apercu.md`.

```bash
cargo build -j 2                       # via la gate du poste
E1_OUT=resultats.json xvfb-run -a ./target/debug/e1-apercu    # la page mesure, écrit le JSON, ferme l'app
# témoin HTTP (même page, même vidéos) :
node test/serveur-http.mjs 8099 &      # écrit le JSON reçu dans E1_OUT
E1_URL=http://127.0.0.1:8099/index.html ./target/debug/e1-apercu
```

Les vidéos de `www/media/` viennent de ffmpeg (`testsrc` 1080p H.264 20 s, proxy 540p H.264 et VP9).
`www/vendor/` : lecteur `@hyperframes/player` 0.9.104 et GSAP 3.14.2 (copies de npm, pour l'essai seulement).

## Régénérer les fichiers non suivis

`www/media/` et `www/vendor/` ne sont pas dans git (vidéos générées, copies de paquets tiers) :

```bash
mkdir -p www/media www/vendor
ffmpeg -f lavfi -i testsrc=size=1920x1080:rate=30:duration=20 -f lavfi -i sine=duration=20 \
  -c:v libx264 -pix_fmt yuv420p -c:a aac -movflags +faststart www/media/test-1080.mp4
ffmpeg -i www/media/test-1080.mp4 -vf scale=-2:540 -c:v libx264 -crf 28 -c:a aac -movflags +faststart www/media/proxy-540.mp4
ffmpeg -i www/media/test-1080.mp4 -vf scale=-2:540 -c:v libvpx-vp9 -b:v 0 -crf 40 -c:a libopus www/media/proxy-540.webm
npm pack @hyperframes/player@0.9.104 gsap@3.14.2   # puis copier les fichiers dist dans www/vendor/
```
