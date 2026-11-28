# Parité de Deepwater — synthèse du 22 novembre 2026

Cet audit répond à deux questions : les versions natives (Qt sur Mac, Windows et iPhone) sont-elles raccord entre elles, et le port multiplateforme (Deepwater Cross, Tauri) est-il aussi complet qu'elles. Il a été fait en lisant le code des deux applications, page par page, sans rien compiler ni lancer : ce qui ne se voit qu'à l'écran ou sur un appareil reste à vérifier. Les rapports détaillés, avec les références fichier:ligne, sont dans ce dossier (`native-parity.md` et les cinq `cross-*.md`).

## Les versions natives ne sont pas raccord

Toutes les pages de données marchent de la même façon sur les trois plateformes : Global, Actualités, Économie, Positionnement, Marché, Sources et Charts, Pine compris. L'écart vient des fonctions qui lancent un programme auxiliaire ou qui s'appuient sur un framework Apple : seul le Mac a l'application complète.

Sur Windows, l'entraînement ML est refusé (le bac à sable n'existe que sur Mac) et l'application conseille à tort d'installer Python. Les modèles locaux tournent sur le processeur seulement, sans bac à sable. Les PDF de Bank Research affichent « fichier illisible », la traduction des titres, le YouTube en direct de Squawk, les notifications système des alertes et les probabilités RBA/RBNZ manquent. Claude Code, les agents et le MCP existent dans le code mais n'ont jamais tourné sur Windows, et le bouton Annuler n'arrête pas Claude Code.

Sur iPhone, iOS interdit de lancer un programme : Claude Code, les agents, le MCP, l'entraînement ML et les modèles locaux sont absents, alors que l'application laisse télécharger des modèles de plusieurs gigaoctets. Les vues 3D de Macro data sont très probablement noires (shaders refusés par le téléphone), Charts garde la mise en page bureau, et rien ne tourne en arrière-plan.

Une partie de ces écarts est impossible à combler (lancer un programme sur iPhone). Le reste n'a simplement pas été fait : les PDF et YouTube sur Windows, la traduction et la 3D sur iPhone, les modèles locaux dans l'application iPhone elle-même. Les trois paquets sont non signés ou signés ad hoc, et le `.dmg` vise Apple Silicon avec macOS 26.

## Le port Cross n'est pas encore aussi complet que les versions natives

Les 28 pages sont portées, et la plupart de près : mêmes sources (les 68 du registre Qt), mêmes calculs, mêmes fichiers, Charts complet avec ses 92 indicateurs, l'API locale et le flux d'ordres. Cross fait même mieux sur quelques points : PDF lisibles partout, modèles locaux sur téléphone, Charts en mise en page téléphone, entraînement ML prévu sur Windows et Linux (jamais lancé).

Les manques qui comptent, du plus important au moins important :

- **Les données d'un utilisateur Qt ne suivent pas.** Cross a son propre dossier de données et ne lit ni les réglages ni les fichiers du Qt (journal, alertes, état de Charts, historiques de probabilités, clés). Rien ne les importe, et certains historiques ne se retéléchargent pas.
- **Les pages repartent à zéro à chaque visite.** Seule la page affichée existe : quitter un onglet perd la sélection, les filtres, le zoom, le défilement, et rien n'est préchargé au démarrage comme dans le Qt. Une alerte de Charts qui se déclenche pendant qu'on est ailleurs ne prévient pas.
- **Aucun service de traduction.** News Feed, Squawk et l'Overview n'ont pas la traduction anglais → français (le Qt l'avait sur Mac).
- **Les probabilités RBA et RBNZ manquent** sur toutes les plateformes (le Qt les lisait par OCR sur Mac et iPhone).
- **Les thèmes clairs ne touchent pas les canvas** : environ vingt pages restent sombres dans Glacier, Dune ou Sakura.
- **Les notifications d'alertes** passent par une API web absente des webviews macOS, iOS et Android.
- **Data › Technical data** n'a pas le carnet d'ordres en direct ni le footprint en direct ; **Data › Macro data** commence en 2000 au lieu des années 1940–1960.
- Plus petits : l'export PNG/CSV de Charts et les sauvegardes de Bank Research peuvent ne rien faire selon la webview, les fenêtres natives d'ouverture de fichier manquent dans Track Record, la mention TradingView exigée par la licence est absente, les états de santé des sources restent « non contacté » jusqu'à la première réponse, le menu macOS et plusieurs raccourcis manquent, de nombreux crochets de test et options de lancement (`--screenshot`, `--layout-audit`…) n'existent pas, iOS n'est pas dans le workflow de release, et les deux applications s'appellent « Deepwater.app ».

Ce qui reste à établir en lançant les applications : le rendu et la vitesse page par page, le comportement réel des webviews (téléchargements, notifications, YouTube, pdf.js) sur chaque plateforme, les modèles locaux sur un vrai téléphone, l'entraînement ML sur Windows et Linux, et les fonctions à programme auxiliaire du Qt sur Windows.
