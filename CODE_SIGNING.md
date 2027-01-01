# Code signing policy

Les versions publiées à ce jour ne sont pas signées. Voix naturelle prépare une candidature auprès de [SignPath Foundation](https://signpath.org/). La Fondation n’a pas encore approuvé le projet. Le nom de l’éditeur sur un éventuel certificat de la Fondation serait **SignPath Foundation**.

## Procédure prévue

Le responsable du dépôt, [karimbel](https://github.com/karimbel), assure la maintenance du code et la revue des contributions. Pour les versions à signer, il examinera aussi la demande de signature avant de l’approuver manuellement. Les accès à GitHub et à SignPath devront être protégés par une authentification multifacteur.

GitHub Actions compile le code source du tag de publication et crée l’installateur Windows. La demande de signature portera sur les exécutables du projet. Les bibliothèques tierces conserveront leurs propres signatures éventuelles. La présence du modèle Supertonic 3 sous OpenRAIL-M dans l’installateur doit être signalée à la Fondation pour évaluer son admissibilité.

## Vérification d’un téléchargement

Téléchargez l’installateur depuis les [publications officielles](https://github.com/karimbel/voix-naturelle/releases). Dans les propriétés du fichier sous Windows, ouvrez **Signatures numériques** si cet onglet existe. Vérifiez le nom du signataire et la validité de la signature dans **Détails**. Comparez ces informations avec les notes de la version concernée.

[Politique de confidentialité](PRIVACY.md)
