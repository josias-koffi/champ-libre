import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Bouton } from '../composants/Bouton'
import { Icone } from '../composants/Icone'
import { Puce } from '../composants/Puce'
import type { AffichageProjet, Autonomie, Evenement, Format, Projet as DonneesProjet } from '../types'
import { joindre, reagirAEvenement } from './projet/evenements'
import { Discussion } from './projet/discussion/Discussion'
import { EnregistrerTemplate } from './templates/EnregistrerTemplate'
import { deuxDerniers } from './projet/format'
import { IconeCoteACote, IconeOuvrir, IconePleinFond } from './projet/icones'
import { MenuBudget } from './projet/MenuBudget'
import { MenuAutonomie } from './projet/MenuAutonomie'
import { MenuFormats } from './projet/MenuFormats'
import { MenuMarque } from './projet/MenuMarque'
import { TiroirFichiers } from './projet/TiroirFichiers'
import { BarreLecture, CadreApercu, EtatVideApercu } from './projet/apercu/Apercu'
import { EssaiCourt } from './projet/apercu/EssaiCourt'
import { Preparation } from './projet/apercu/Preparation'
import { useApercu } from './projet/apercu/useApercu'
import { useRendu } from './projet/apercu/useRendu'
import { useSousTitres } from './projet/apercu/useSousTitres'
import { useClips } from './projet/export/useClips'
import { aUneTranscription } from './projet/export/transcrit'
import { Export } from './projet/export/Export'
import { BarreSources } from './projet/sources/BarreSources'
import { useSources } from './projet/sources/useSources'
import { EditeurTranscription } from './projet/transcription/EditeurTranscription'
import { TiroirVersions } from './projet/versions/TiroirVersions'
import styles from './Projet.module.css'

export type PropsProjet = {
  /** Chemin relatif du projet. */
  chemin: string
  /** Chemin absolu du dossier de travail (pour le fil d'Ariane). */
  dossierTravail: string
  /** Revenir à l'écran Projets. */
  onRetour: () => void
  /** Le projet a été renommé ou déplacé sur le disque. */
  onCheminChange: (nouveau: string) => void
  /** Le projet a été supprimé : retour à Projets avec ce message. */
  onDisparu: (message: string) => void
  /** Ouvre l'écran Marques (lien « Créer une marque » du menu) ; masqué s'il manque. */
  onOuvrirMarques?: () => void
  /** Ouvre l'écran Réglages (lien du menu Budget) ; masqué s'il manque. */
  onOuvrirReglages?: () => void
  /** Ouvre l'écran Templates (lien après « Enregistrer comme template ») ; masqué s'il manque. */
  onOuvrirTemplates?: () => void
  /** Invite de la discussion tant qu'elle est vide (point de départ choisi à la création). */
  invite?: string
  /** Texte déjà écrit dans le champ de la discussion (tapé dans l'onboarding), envoyé par la personne. */
  texte?: string
}

/** Format que remplit l'écran en plein fond : un autre format s'affiche en guide pointillé. */
const FORMAT_ECRAN: Format = '16:9'

const RAPPORTS: Record<Format, number> = { '16:9': 16 / 9, '9:16': 9 / 16, '1:1': 1, '4:5': 4 / 5 }

const DELAI_TIROIR_MS = 150

function dernierSegment(chemin: string): string {
  return chemin.split('/').filter(Boolean).pop() ?? chemin
}

export function Projet({ chemin, dossierTravail, onRetour, onCheminChange, onDisparu, onOuvrirMarques, onOuvrirReglages, onOuvrirTemplates, invite, texte }: PropsProjet) {
  const [projet, setProjet] = useState<DonneesProjet | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [format, setFormat] = useState<Format | null>(null)
  const [plein, setPlein] = useState(false)
  // Tiroir ouvert : un seul à la fois, ou aucun.
  const [tiroir, setTiroir] = useState<'fichiers' | 'versions' | null>('fichiers')
  const [sous, setSous] = useState('')
  const [versionTiroir, setVersionTiroir] = useState(0)
  const [erreurOuvrir, setErreurOuvrir] = useState<string | null>(null)
  const [enregistrerTemplate, setEnregistrerTemplate] = useState(false)
  // null tant que le réglage n'est pas lu : rien ne clignote d'une mise en page à l'autre.
  const [affichage, setAffichage] = useState<AffichageProjet | null>(null)

  const boutonPleinRef = useRef<HTMLButtonElement>(null)
  const boutonSortirRef = useRef<HTMLButtonElement>(null)
  const dejaPlein = useRef(false)

  // Valeurs lues par l'écouteur d'événements, sans le ré-abonner à chaque rendu.
  const etat = useRef({ chemin, sous, projet, onCheminChange, onDisparu })
  etat.current = { chemin, sous, projet, onCheminChange, onDisparu }

  const lireProjet = useCallback(
    (cheminProjet: string): Promise<DonneesProjet> => invoke<DonneesProjet>('projet_lire', { chemin: cheminProjet }),
    [],
  )

  // Mise en page enregistrée ; en cas d'échec de lecture, le plein fond par défaut.
  useEffect(() => {
    let annule = false
    invoke<AffichageProjet>('reglages_affichage_lire')
      .then((a) => !annule && setAffichage(a === 'cote_a_cote' ? 'cote_a_cote' : 'plein_fond'))
      .catch(() => !annule && setAffichage('plein_fond'))
    return () => {
      annule = true
    }
  }, [])

  // Chargement du projet (et nouveau chargement si le chemin change).
  useEffect(() => {
    let annule = false
    setErreur(null)
    lireProjet(chemin)
      .then((p) => {
        if (!annule) setProjet(p)
      })
      .catch((e: unknown) => {
        if (!annule) setErreur(String(e))
      })
    return () => {
      annule = true
    }
  }, [chemin, lireProjet])

  const formatActif: Format = format ?? '16:9'
  const apercu = useApercu({ projet: chemin, format: formatActif, onFormat: setFormat })
  const rendu = useRendu({
    projet: chemin,
    format: formatActif,
    dureeS: apercu.dureeComposition,
    lireVideo: apercu.lireVideo,
    rechargerApercu: apercu.recharger,
    revenirComposition: apercu.revenirComposition,
    annoncerPreparation: apercu.annoncerPreparation,
  })
  const exportOuvert = rendu.exportEtat !== null
  const sources = useSources(chemin)
  // Source dont la transcription est en correction (`sources/clip.mp4`).
  const [correction, setCorrection] = useState<string | null>(null)
  const transcrit = aUneTranscription(sources.sources)
  const clips = useClips(chemin, rendu.exportEtat?.type === 'choix')
  // Les sous-titres de l'aperçu se recalculent quand la composition change ou qu'une transcription bouge.
  const signatureTranscriptions = sources.sources.map((s) => `${s.chemin}:${s.transcription.etat}`).join('|')
  const sousTitres = useSousTitres({
    projet: chemin,
    format: formatActif,
    disponible: transcrit,
    version: `${apercu.rechargements}|${signatureTranscriptions}|${correction === null ? 'ferme' : 'ouvert'}`,
  })

  // Formats à montrer : ceux du projet, puis les compositions trouvées dans scenes/ qu'il ne déclare pas.
  const formatsProjet = projet?.formats
  const formatsDetectes = useMemo<Format[]>(() => {
    if (!formatsProjet || !apercu.info?.pret) return []
    return apercu.info.compositions
      .filter((c) => c.url !== null && !formatsProjet.includes(c.format))
      .map((c) => c.format)
  }, [apercu.info, formatsProjet])

  // Format de l'image : le premier du projet, tant que le choix reste valide.
  useEffect(() => {
    if (!formatsProjet) return
    setFormat((actuel) =>
      actuel && (formatsProjet.includes(actuel) || formatsDetectes.includes(actuel)) ? actuel : (formatsProjet[0] ?? '16:9'),
    )
  }, [formatsProjet, formatsDetectes])
  const basculerLecture = apercu.basculer

  // Raccourcis : F pour le plein champ, Espace pour lire ou mettre en pause (hors champs de saisie et boutons,
  // qui gardent leur propre Espace).
  useEffect(() => {
    if (exportOuvert) return
    const surTouche = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return
      const cible = e.target instanceof HTMLElement ? e.target : null
      if (cible) {
        const saisie =
          cible.isContentEditable ||
          cible.tagName === 'TEXTAREA' ||
          cible.tagName === 'SELECT' ||
          (cible.tagName === 'INPUT' && (cible as HTMLInputElement).type !== 'range')
        if (saisie) return
      }
      if (e.key === 'f' || e.key === 'F') {
        e.preventDefault()
        setPlein((p) => !p)
      } else if (e.key === ' ' && !cible?.closest('button, a, [role="tab"], [role="radio"], [role="menuitem"]')) {
        e.preventDefault()
        basculerLecture()
      }
    }
    window.addEventListener('keydown', surTouche)
    return () => window.removeEventListener('keydown', surTouche)
  }, [exportOuvert, basculerLecture])

  // Écoute du disque.
  useEffect(() => {
    let fini = false
    let desabonner: (() => void) | null = null
    let minuteur: ReturnType<typeof setTimeout> | null = null

    const relireTiroirPlusTard = () => {
      if (minuteur) clearTimeout(minuteur)
      minuteur = setTimeout(() => setVersionTiroir((v) => v + 1), DELAI_TIROIR_MS)
    }

    const disparu = () => {
      const nom = etat.current.projet?.nom ?? dernierSegment(etat.current.chemin)
      etat.current.onDisparu(`Le projet « ${nom} » a été supprimé ou déplacé hors du dossier de travail.`)
    }

    listen<Evenement>('arbre:change', (evt) => {
      const { chemin: c, sous: s } = etat.current
      const reaction = reagirAEvenement(evt.payload, c, joindre(c, s))
      switch (reaction.action) {
        case 'relire_tiroir':
          relireTiroirPlusTard()
          break
        case 'relire_projet':
          lireProjet(c)
            .then((p) => !fini && setProjet(p))
            .catch((e: unknown) => !fini && setErreur(String(e)))
          break
        case 'deplace':
          etat.current.onCheminChange(reaction.nouveau)
          break
        case 'disparu':
          disparu()
          break
        case 'rescanner':
          lireProjet(c)
            .then((p) => {
              if (fini) return
              setProjet(p)
              relireTiroirPlusTard()
            })
            .catch(() => !fini && disparu())
          break
        case 'aucune':
          break
      }
    }).then((off) => {
      if (fini) off()
      else desabonner = off
    })

    return () => {
      fini = true
      if (minuteur) clearTimeout(minuteur)
      desabonner?.()
    }
  }, [lireProjet])

  // Plein champ : Échap en sort, et le focus suit le bouton qui apparaît.
  useEffect(() => {
    if (!plein) {
      if (dejaPlein.current) boutonPleinRef.current?.focus()
      dejaPlein.current = false
      return
    }
    dejaPlein.current = true
    boutonSortirRef.current?.focus()
    const surTouche = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setPlein(false)
    }
    window.addEventListener('keydown', surTouche)
    return () => window.removeEventListener('keydown', surTouche)
  }, [plein])

  const segmentsChemin = chemin.split('/').filter(Boolean)
  const avant = [...deuxDerniers(dossierTravail), ...segmentsChemin.slice(0, -1)]
  const nom = projet?.nom ?? dernierSegment(chemin)
  const rapport = RAPPORTS[formatActif]
  const autonomie: Autonomie = projet?.autonomie ?? 'propose_et_attends'

  function choisirAffichage(choix: AffichageProjet) {
    if (choix === affichage) return
    setAffichage(choix)
    setErreurOuvrir(null)
    invoke('reglages_affichage_ecrire', { affichage: choix }).catch((e: unknown) =>
      setErreurOuvrir(`Ce choix n'a pas pu être enregistré : ${String(e)}`),
    )
  }

  // Mise à jour optimiste ; si l'écriture échoue, on revient à la valeur d'avant et on le dit.
  function choisirAutonomie(choix: Autonomie) {
    const avant = autonomie
    if (!projet || choix === avant) return
    setErreurOuvrir(null)
    setProjet((p) => (p ? { ...p, autonomie: choix } : p))
    invoke('projet_autonomie_ecrire', { chemin, autonomie: choix }).catch((e: unknown) => {
      setProjet((p) => (p && p.autonomie === choix ? { ...p, autonomie: avant } : p))
      setErreurOuvrir(`Le niveau d'autonomie n'a pas pu être enregistré : ${String(e)}`)
    })
  }

  // Mise à jour optimiste ; si l'écriture échoue, on revient à la liste d'avant et on le dit.
  function changerFormats(formats: Format[]) {
    const avant = projet?.formats
    if (!projet || !avant) return
    setErreurOuvrir(null)
    setProjet((p) => (p ? { ...p, formats } : p))
    invoke('projet_formats_ecrire', { chemin, formats }).catch((e: unknown) => {
      setProjet((p) => (p && p.formats === formats ? { ...p, formats: avant } : p))
      setErreurOuvrir(`Les formats n'ont pas pu être enregistrés : ${String(e)}`)
    })
  }

  // Le rattachement est fait côté Rust (copie dans <projet>/marque/) : on met l'état à jour et on recharge l'aperçu.
  function changerMarque(marque: string | null) {
    setErreurOuvrir(null)
    setProjet((p) => (p ? { ...p, marque } : p))
    void apercu.recharger().catch(() => {})
  }

  function ouvrirDossier() {
    setErreurOuvrir(null)
    invoke('ouvrir_dans_gestionnaire', { chemin }).catch((e: unknown) => setErreurOuvrir(String(e)))
  }

  /** Ouvre un dossier du projet (`rendus/v2`) dans le gestionnaire de fichiers. */
  function ouvrirDossierRelatif(relatif: string) {
    setErreurOuvrir(null)
    invoke('ouvrir_dans_gestionnaire', { chemin: `${chemin}/${relatif}` }).catch((e: unknown) =>
      setErreurOuvrir(String(e)),
    )
  }

  if (erreur && !projet) {
    return (
      <div className={styles.erreurPage}>
        <p role="alert">{erreur}</p>
        <Bouton onClick={onRetour}>Retour aux projets</Bouton>
      </div>
    )
  }
  if (affichage === null) return <div className={styles.page} />

  const fond = affichage === 'plein_fond'
  const lectureVideo = apercu.media !== null

  function annulerPreparation() {
    invoke('rendu_preparation_annuler')?.catch?.(() => {})
    rendu.annulerRendu()
    apercu.fermerPreparation()
  }

  function reessayerPreparation() {
    apercu.annoncerPreparation()
    invoke('rendu_preparer')?.catch?.((e: unknown) => setErreurOuvrir(String(e)))
  }

  const bandeau = apercu.preparation && (
    <div className={styles.bandeau}>
      <Preparation etat={apercu.preparation} onAnnuler={annulerPreparation} onReessayer={reessayerPreparation} />
    </div>
  )

  const puces = (
    <div className={styles.barreImage}>
      <BarreLecture apercu={apercu} sousTitres={sousTitres} />
      <div role="group" aria-label="Format de l'image" className={styles.formats}>
        {(projet?.formats ?? []).map((f) => (
          <Puce key={f} active={f === formatActif} onClick={() => setFormat(f)}>
            {f}
          </Puce>
        ))}
        {formatsDetectes.map((f) => (
          <Puce
            key={f}
            detectee
            active={f === formatActif}
            title="Composition trouvée dans scenes/, pas encore dans le projet"
            onClick={() => setFormat(f)}
          >
            {f}
          </Puce>
        ))}
        {projet && <MenuFormats declares={projet.formats} onChanger={changerFormats} />}
      </div>
      <EssaiCourt
        format={formatActif}
        etat={rendu.essai}
        lectureVideo={lectureVideo}
        onLancer={() => void rendu.lancerEssai()}
        onAnnuler={rendu.annulerRendu}
        onRevenirComposition={apercu.revenirComposition}
      />
    </div>
  )

  const sortir = (
    <button
      type="button"
      ref={boutonSortirRef}
      className={styles.sortir}
      aria-keyshortcuts="Escape"
      onClick={() => setPlein(false)}
    >
      <Icone nom="plein-champ" taille={16} />
      Quitter le plein champ
    </button>
  )

  const boutonExporter = (classe?: string) => (
    <Bouton taille="petite" variante="principal" className={classe} onClick={rendu.ouvrirExport}>
      Exporter
    </Bouton>
  )

  // Plein champ : pas de barre, seulement « Exporter » en haut à droite.
  const barrePlein = boutonExporter(styles.exporterPlein)

  const entete = (
    <header className={styles.barre}>
        <div className={styles.identite}>
          <h1 className={styles.titre}>{nom}</h1>
          <nav aria-label="Fil d'Ariane" className={styles.ariane}>
            <ol>
              {avant.map((seg, i) => (
                <li key={i}>
                  <button type="button" onClick={onRetour}>
                    {seg}
                  </button>
                  <span aria-hidden="true">/</span>
                </li>
              ))}
              <li>
                <span aria-current="page">{dernierSegment(chemin)}</span>
              </li>
            </ol>
          </nav>
        </div>
        <div className={styles.actions}>
          <Bouton taille="petite" onClick={ouvrirDossier}>
            <IconeOuvrir />
            Ouvrir le dossier
          </Bouton>
          <Bouton taille="petite" onClick={() => setEnregistrerTemplate(true)}>
            Enregistrer comme template
          </Bouton>
          <MenuMarque
            projet={chemin}
            marque={projet?.marque}
            onChange={changerMarque}
            onErreur={setErreurOuvrir}
            onOuvrirMarques={onOuvrirMarques}
          />
          <MenuAutonomie valeur={autonomie} onChoisir={choisirAutonomie} />
          <MenuBudget projet={chemin} onOuvrirReglages={onOuvrirReglages} />
          <div role="radiogroup" aria-label="Mise en page" className={styles.choixAffichage}>
            <button
              type="button"
              role="radio"
              aria-checked={fond}
              aria-label="Plein fond"
              title="Plein fond"
              onClick={() => choisirAffichage('plein_fond')}
            >
              <IconePleinFond />
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={!fond}
              aria-label="Côte à côte"
              title="Côte à côte"
              onClick={() => choisirAffichage('cote_a_cote')}
            >
              <IconeCoteACote />
            </button>
          </div>
          <PleinBouton refBouton={boutonPleinRef} onClick={() => setPlein(true)} />
          {boutonExporter()}
        </div>
    </header>
  )

  const alerte = !plein && erreurOuvrir && (
    <p role="alert" className={styles.alerteBarre}>
      {erreurOuvrir}
    </p>
  )

  const discussion = (
    <Discussion
      projet={chemin}
      placeholder={invite}
      texteInitial={texte}
      className={styles.discussion}
      onAjouter={() => void sources.ajouter()}
      jointes={sources.jointes}
      sources={sources.sources}
      onRetirerJointe={(id) => void sources.retirerJointe(id)}
      onJointesEnvoyees={sources.jointesEnvoyees}
      barre={
        <BarreSources
          sources={sources.sources}
          erreur={sources.erreur}
          onAnnuler={(c) => void sources.annuler(c)}
          onRelancer={() => void sources.relancer()}
        />
      }
    />
  )

  const ongletTiroir = (id: 'fichiers' | 'versions', libelle: string) => (
    <button
      type="button"
      role="tab"
      id={`onglet-${id}`}
      aria-selected={tiroir === id}
      aria-controls={`panneau-${id}`}
      onClick={() => setTiroir((o) => (o === id ? null : id))}
    >
      {libelle}
    </button>
  )

  const tiroirs = (
    <section aria-label="Tiroirs" className={styles.tiroirs}>
      <div role="tablist" aria-label="Tiroirs" className={styles.onglets}>
        {ongletTiroir('fichiers', 'Fichiers')}
        <button
          type="button"
          role="tab"
          aria-selected="false"
          aria-disabled="true"
          title="Bientôt disponible"
          tabIndex={-1}
          onClick={(e) => e.preventDefault()}
        >
          Timeline <span className={styles.bientot}>bientôt</span>
        </button>
        {ongletTiroir('versions', 'Versions')}
      </div>
      {tiroir === 'fichiers' && (
        <div role="tabpanel" id="panneau-fichiers" aria-labelledby="onglet-fichiers" className={styles.panneau}>
          <TiroirFichiers racine={chemin} sous={sous} onSousChange={setSous} version={versionTiroir} nomProjet={nom}
            sources={sources.sources}
            onCorriger={setCorrection}
          />
        </div>
      )}
      {tiroir === 'versions' && (
        <div role="tabpanel" id="panneau-versions" aria-labelledby="onglet-versions" className={styles.panneau}>
          <TiroirVersions
            versions={rendu.versions}
            essais={rendu.essais}
            enLecture={apercu.media?.chemin ?? null}
            onLire={(c) => void apercu.lireVideo(c).catch((e: unknown) => setErreurOuvrir(String(e)))}
            onRevenir={rendu.revenir}
            onOuvrirDossier={(d) => ouvrirDossierRelatif(d)}
          />
        </div>
      )}
    </section>
  )

  const boiteExport = rendu.exportEtat && (
    <Export
      projet={chemin}
      nomProjet={nom}
      prochaineVersion={rendu.prochaineVersion}
      dureeS={apercu.dureeComposition}
      formatsProjet={projet?.formats ?? []}
      estimer={rendu.estimer}
      transcrit={transcrit}
      clips={clips}
      resume={rendu.resume}
      etat={rendu.exportEtat}
      onExporter={(d) => void rendu.exporter(d)}
      onAnnuler={rendu.annulerExport}
      onOuvrirDossier={() => {
        const e = rendu.exportEtat
        if (e?.type === 'fini' && e.resultat.type === 'version') ouvrirDossierRelatif(`rendus/v${e.resultat.numero}`)
      }}
      onFermer={rendu.fermerExport}
    />
  )

  const boiteTemplate = enregistrerTemplate && (
    <EnregistrerTemplate
      projet={chemin}
      nomProjet={nom}
      onFermer={() => setEnregistrerTemplate(false)}
      onOuvrirTemplates={
        onOuvrirTemplates &&
        (() => {
          setEnregistrerTemplate(false)
          onOuvrirTemplates()
        })
      }
    />
  )

  const boiteCorrection = correction && (
    <EditeurTranscription projet={chemin} source={correction} onFermer={() => setCorrection(null)} />
  )

  if (fond) {
    const guide = formatActif !== FORMAT_ECRAN
    return (
      <div className={`${styles.page} ${styles.pageFond} ${plein ? styles.pagePlein : ''}`} data-affichage="plein_fond" data-plein={plein}>
        <div className={styles.fond} role="img" aria-label="Image en plein fond" data-testid="image-fond">
          <div className={styles.coins} aria-hidden="true" data-testid="coins">
            <span className={`${styles.coin} ${styles.hg}`} />
            <span className={`${styles.coin} ${styles.hd}`} />
            <span className={`${styles.coin} ${styles.bd}`} />
            <span className={`${styles.coin} ${styles.bg}`} />
          </div>
        </div>
        {!guide && (
          <div className={styles.coucheImage}>
            <div className={styles.imagePleine}>
              <CadreApercu apercu={apercu} format={formatActif} sousTitres={sousTitres} />
            </div>
          </div>
        )}
        <div className={styles.zoneGuide}>
          {guide ? (
            <div
              className={styles.guide}
              data-testid="guide"
              data-format={formatActif}
              style={{ ['--rapport' as string]: String(rapport), aspectRatio: `${rapport}` }}
            >
              <CadreApercu apercu={apercu} format={formatActif} sousTitres={sousTitres} />
              <span className={styles.etiquetteGuide} aria-hidden="true">
                {formatActif}
              </span>
            </div>
          ) : null}
          <EtatVideApercu apercu={apercu} format={formatActif} />
        </div>
        {plein ? barrePlein : entete}
        {alerte}
        {bandeau}
        {!plein && discussion}
        {!plein && tiroirs}
        {puces}
        {plein && sortir}
        {boiteExport}
        {boiteCorrection}
        {boiteTemplate}
      </div>
    )
  }

  const cadre = (
    <div className={styles.zoneImage} data-testid="zone-image">
      <div
        className={styles.cadre}
        role="group"
        aria-label={`Image, format ${formatActif}`}
        data-format={formatActif}
        style={{ ['--rapport' as string]: String(rapport), aspectRatio: `${rapport}` }}
      >
        <CadreApercu apercu={apercu} format={formatActif} sousTitres={sousTitres} />
        <EtatVideApercu apercu={apercu} format={formatActif} />
      </div>
      {bandeau}
      {puces}
      {plein && sortir}
    </div>
  )

  return (
    <div className={`${styles.page} ${plein ? styles.pagePlein : ''}`} data-affichage="cote_a_cote" data-plein={plein}>
      {plein ? barrePlein : entete}
      {alerte}
      <div className={styles.zones}>
        {!plein && discussion}
        {cadre}
      </div>
      {!plein && tiroirs}
      {boiteExport}
      {boiteCorrection}
      {boiteTemplate}
    </div>
  )
}

function PleinBouton({
  refBouton,
  onClick,
}: {
  refBouton: RefObject<HTMLButtonElement | null>
  onClick: () => void
}) {
  return (
    <button
      type="button"
      ref={refBouton}
      className={styles.boutonPlein}
      aria-keyshortcuts="Escape"
      onClick={onClick}
    >
      <Icone nom="plein-champ" taille={16} />
      Plein champ
    </button>
  )
}
