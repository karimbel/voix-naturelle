# Voix naturelle

Application Windows de synthèse vocale, écrite en Rust. La voix (modèle Supertonic 3) est calculée
sur l'ordinateur : ni compte, ni clé API, ni connexion.

- 10 voix, 31 langues, vitesse de 0,7× à 1,6×, trois niveaux de qualité
- le passage lu est surligné ; pause, phrase précédente ou suivante
- ouverture de fichiers texte (bouton ou glisser-déposer), export WAV
- `Ctrl+Entrée` : lire / pause · `Échap` : arrêter

## Installer (Windows 10 et 11, 64 bits)

Téléchargez `Voix-naturelle-0.3.0-windows-x64.zip` dans la page **Releases**, décompressez tout le dossier
puis lancez `Voix naturelle.exe`. Rien d’autre à installer.

![Interface de Voix naturelle](assets/interface.png)

Cliquez sur un portrait pour sélectionner la voix. Son identifiant apparaît au survol.
De gauche à droite, F1 à F5 correspondent à Léa, Inès, Clara, Jade et Rose.
M1 à M5 correspondent à Hugo, Noé, Paul, Louis et Amir.

Placez le curseur dans le script puis cliquez sur **Pause** ou **Respiration** au-dessus du texte.
Pour modifier la durée d’une pause, changez le nombre de secondes entre les crochets.

## Scripts avec timecodes

```text
00:00   [Toits de Lyon • Démarrer à voix basse.]
Cinq heures du matin. Vous dormez encore ? [pause 2 s] Écoutez.
[respiration] Un moteur démarre.

00:20   [Marché]
Bonjour à tous.
```

Le texte est lu à partir de son timecode. Les indications entre crochets ne sont pas lues.
`[pause]` (1 s), `[pause courte]`, `[longue pause]`, `[pause 2,5 s]` et `[respiration]` sont jouées à l'endroit
où elles sont écrites. Dans l’éditeur, les pauses apparaissent en ambre, les respirations en bleu
et chaque voix a sa propre couleur. Le menu **Dialogue → Indications de jeu** insère
`[appuyer]`, `[ton complice]` ou `[normal]`. Ces trois repères visuels ne modifient pas la voix.
Les autres notes restent grises. Les fichiers SRT et VTT sont convertis en lignes « 00:05 texte » à l'ouverture.

Cliquez sur un badge pour le sélectionner en entier. Cliquez ensuite sur **Supprimer** ou
appuyez sur **Suppr** ou **Retour arrière**. Un double-clic permet de modifier un mot
ou la durée d’une pause. **Suppr** juste avant le badge et **Retour arrière** juste après
le retirent aussi en un seul geste.
Si un texte est trop long pour tenir avant le suivant, la voix accélère (jusqu'à 1,8×), puis décale la suite
et le signale.

## Studio vocal — version 0.2.0

### Écrire un dialogue

Sélectionnez un portrait et cliquez sur **Écouter** pour entendre une courte présentation en français.
Cette préécoute interrompt la lecture en cours et laisse le script intact.
Chaque personnage a son propre texte de présentation. Le profil sous les portraits décrit
le rôle proposé pour la voix. Cliquez sur l’étoile à côté du prénom pour ajouter ou retirer
un favori. Les favoris apparaissent en premier dans **Dialogue** et restent mémorisés sur ce PC.

Placez le curseur avant une réplique et choisissez un prénom dans **Dialogue**.
La voix choisie reste active jusqu’à la balise suivante. Le portrait sélectionné sert de voix par
défaut avant la première balise. Les codes F1 à M5 sont aussi reconnus dans les balises.

```text
[voix Léa] Bonjour Hugo ! Tu entends la pluie ?

[voix Hugo] Oui. [pause 1 s] On dirait que l’orage approche.

[voix Jade] Rentrez vite, le café est prêt !
```

Les balises fonctionnent aussi avec les timecodes et à l’export WAV.
La bouche des avatars suit l’intensité du signal, sans analyse des phonèmes.

### Régler la narration et les effets

Le menu **Narration** ajuste le débit et les pauses naturelles. Le curseur **Vitesse** reste
un réglage supplémentaire. Les pauses écrites dans le script gardent leur durée.

| Narration | Débit relatif | Pause entre paragraphes à 1× |
|---|---:|---:|
| Naturelle | 100 % | 0,75 s |
| Documentaire | 94 % | 0,90 s |
| Podcast | 105 % | 0,52 s |
| Conte | 88 % | 1,05 s |
| Publicité | 116 % | 0,36 s |
| Bande-annonce | 91 % | 1,35 s |

Dans **Effet vocal**, choisissez **Radio ancienne**, **Téléphone**, **Robot** ou **Cathédrale**.
Le même effet s’applique à toutes les voix du dialogue, à la préécoute et à l’export WAV.
L’ambiance est ajoutée ensuite. La réverbération de la cathédrale se prolonge de 1,6 s à la fin.
Pour retrouver le son initial, choisissez **Naturelle** et **Aucun**.

### Écouter et exporter

- La durée précédée de ≈ est une estimation à 150 mots par minute, ajustée selon la vitesse, les pauses et les repères. La durée réelle apparaît une fois la synthèse terminée.
- Pendant la lecture ou la pause, cliquez sur la partie déjà générée de la forme d’onde pour changer de position. Les passages audio restent en mémoire durant la lecture.
- Le volume du lecteur ne change pas le fichier exporté. Le niveau d’ambiance s’applique à l’écoute et au WAV. Choisissez **Aucune** pour isoler la voix. Les trois fonds sont des boucles synthétisées sur le PC.
- **Focus** masque les réglages. La roue dentée ouvre le choix du thème et des six couleurs.

### Retrouver un script

Dans **Bibliothèque → Projets**, donnez un nom au script puis cliquez sur **Enregistrer une copie**.
Chaque copie conserve le texte, la voix par défaut, la langue, la vitesse, la qualité, le suivi
des timecodes, le mode de narration, l’effet vocal et le fond sonore. La miniature est le portrait de la voix par défaut.

**Bibliothèque → Historique** conserve localement les 20 dernières générations distinctes
avec leur texte et leurs réglages. **Réécouter** relance la synthèse sans remplacer le script
ouvert. Le résultat peut varier légèrement. Pour garder une prise exacte, exportez-la en WAV.
**Effacer l’historique** conserve les projets et les WAV exportés.

## Suivi des fonctionnalités

Le studio fonctionne **100 % en local et hors ligne**.
Les profils décrivent les personnages. Le moteur ne simule pas automatiquement leurs émotions.

### Les cinq priorités de la version 0.2.0

- [x] Animer l’avatar pendant la lecture avec un clignement des yeux, des mouvements de bouche synchronisés et un halo pulsant autour de la voix active.
- [x] Permettre de préécouter chaque voix avec une courte phrase de présentation.
- [x] Afficher une forme d’onde animée qui suit la lecture.
- [x] Estimer la durée audio avant la génération en tenant compte de la vitesse et des pauses.
- [x] Ajouter un mode dialogue multivoix pour attribuer une voix à chaque réplique et repérer les personnages par couleur.

### Autres fonctionnalités de la version 0.2.0

#### Apparence et préférences

- [x] Ajouter un bouton de préférences dans la barre supérieure et mémoriser les choix entre les lancements.
- [x] Suivre le thème du système par défaut et permettre de choisir le mode clair ou sombre.
- [x] Proposer six couleurs d’accentuation pour les boutons, curseurs, sélections et animations — menthe, lavande, océan, corail, sakura et ambre.
- [x] Agrandir légèrement les avatars au survol et animer les boutons au survol et au clic.
- [x] Ajouter une ombre légère aux panneaux arrondis et une notification discrète après un export réussi.
- [x] Ajouter un mode concentration qui masque les réglages pour agrandir l’éditeur.

#### Lecteur audio

- [x] Afficher l’avatar et le prénom de la voix active à côté des commandes de lecture centrées.
- [x] Permettre de se déplacer dans l’audio en cliquant sur la forme d’onde.
- [x] Afficher le temps écoulé et la durée totale, avec un réglage du volume.

#### Ambiances et projets

- [x] Proposer des ambiances sonores locales de pluie, de forêt et de café.
- [x] Conserver un historique des générations pour réécouter les pistes.
- [x] Créer une bibliothèque de projets avec une miniature par projet.

## Compiler

```powershell
.\package.ps1
```

Le dossier `dist\Voix naturelle` obtenu est autonome et peut être copié tel quel sur un autre PC.

Le modèle n'est pas versionné. S'il manque, extraire
[sherpa-onnx-supertonic-3-tts-int8-2026-05-11.tar.bz2](https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models)
dans `models/supertonic-3`.

## Ligne de commande

```powershell
& ".\dist\Voix naturelle\Voix naturelle.exe" --synth texte.txt sortie.wav M2 fr 1.1
```

## Tests

`cargo test --release` ; ajouter `-- --include-ignored --test-threads=1` pour les tests d'interface,
qui émettent du son. Ceux-ci demandent de copier `target\release\onnxruntime.dll` dans
`target\release\deps`, sinon Windows charge sa propre version, trop ancienne.

## Licences

Le modèle est sous licence OpenRAIL-M (Supertone), qui autorise l'usage commercial mais interdit
certains usages : la lire avant de distribuer l'application.
sherpa-onnx est sous licence Apache 2.0, ONNX Runtime sous licence MIT.
Les modules `motion` (ressorts) et `shapes` (couleurs) de [Smooth](https://github.com/fursonek/smooth) sont repris
sans modification dans `vendor`, sous licence MIT ou Apache 2.0.
