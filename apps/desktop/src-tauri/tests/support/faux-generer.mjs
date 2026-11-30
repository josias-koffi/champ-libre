// Faux `generer.mjs` pour les tests de l'app : même protocole que le vrai script (une requête JSON sur la
// première ligne de l'entrée, des lignes JSON sur la sortie), sans SDK ni réseau.
//
// Selon le texte demandé : « ECHEC » → erreur du fournisseur ; « LENT » → ne finit jamais (jusqu'à la
// fermeture de l'entrée, qui annule) ; sinon un petit fichier du bon type est écrit.
import fs from "node:fs";

let tampon = "";
const requete = await new Promise((ok) => {
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (d) => {
    tampon += d;
    const i = tampon.indexOf("\n");
    if (i >= 0) ok(JSON.parse(tampon.slice(0, i)));
  });
});
const dire = (o) => process.stdout.write(JSON.stringify(o) + "\n");

process.stdin.on("end", () => {
  dire({ type: "erreur", genre: "annulee", message: "annulée" });
  process.exit(0);
});

if (requete.texte.includes("ECHEC")) {
  dire({ type: "erreur", genre: "autre", message: "modèle indisponible" });
  process.exit(0);
}
dire({ type: "avancement", etape: "en_cours" });
if (requete.texte.includes("LENT")) {
  setInterval(() => dire({ type: "avancement", etape: "en_cours" }), 200);
} else {
  const types = {
    image: ["png", "image/png"],
    voix: ["wav", "audio/wav"],
    video: ["mp4", "video/mp4"],
  };
  const [ext, mime] = types[requete.usage];
  dire({ type: "avancement", etape: "telechargement" });
  const fichier = `${requete.destination}.${ext}`;
  fs.writeFileSync(fichier, "x");
  dire({ type: "fin", fichier, extension: ext, type_mime: mime });
  process.exit(0);
}
