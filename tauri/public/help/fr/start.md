# Deepwater

Deepwater est un terminal de marché construit entièrement sur des sources publiques. Il réunit données macro, actualités, positionnement, marchés en direct, graphiques avec flux d'ordres, journal de trading et outils d'IA. Ce premier chapitre décrit ce que toutes les pages ont en commun ; chacun des chapitres suivants est consacré à un onglet de l'en-tête.

## Interface

### L'en-tête

La première ligne porte le logo Deepwater, les onglets principaux, le crayon qui modifie les onglets, une horloge, l'icône de mise à jour, le **?** qui ouvre cette documentation et l'engrenage des options. La seconde liste les sous-onglets de l'onglet où vous êtes, avec à droite une description en une ligne de la page affichée.

L'horloge donne votre jour, votre date et votre heure locales, et ajoute l'heure UTC quand la place le permet. Quand la fenêtre se resserre, l'en-tête renonce d'abord à l'heure UTC, puis à la date, puis au nom Deepwater, et rapproche les onglets pour qu'ils restent tous visibles.

### Masquer des onglets

Le crayon fait passer l'en-tête en mode édition : chaque onglet et sous-onglet reçoit un petit **✕** dans son coin, et un clic dessus masque cet onglet ou ce sous-onglet. Un **+** apparaît à gauche du crayon ; il liste ce que vous avez masqué, et un clic sur une ligne le remet (**TOUT AFFICHER** remet tout). Cliquez de nouveau sur le crayon, ou appuyez sur Échap, pour quitter le mode édition. Votre choix est conservé d'un lancement à l'autre.

Un onglet masqué n'apparaît plus dans l'en-tête ni dans le menu du téléphone, ⌘1 … ⌘9 et ⌘[ ⌘] le sautent, et Deepwater ne construit plus sa page en arrière-plan. Un onglet, et un sous-onglet dans chaque onglet, restent toujours affichés : leur ✕ manque donc. Si vous masquez la page où vous êtes, Deepwater passe à la suivante qui est affichée. Un lien depuis une autre page (Sources, une alerte) ouvre toujours une page masquée : son onglet s'affiche alors en italique, estompé, tant que vous y êtes.

### Vos propres onglets

Un onglet à vous rassemble des widgets pris dans tous les onglets, placés à votre guise sur une grille. En mode édition (le crayon), la languette sous le crayon ouvre la liste des widgets, et le **+** après les sous-onglets ajoute un sous-onglet. La liste des widgets a une barre latérale de catégories : **Tous**, ou une section à la fois, chacune avec son nombre de widgets ; la recherche porte sur la catégorie choisie, et les nombres la suivent. ⌘W ouvre ou ferme la liste. Un clic montre un aperçu du widget, que vous glissez sur la grille. Le coin d'un widget le redimensionne, et son **ⓘ** explique ce qu'il montre et d'où viennent les données. Un widget qui demande un titre ou une période garde son propre choix.

L'endroit où un widget se pose dépend du pointeur, et la grille le montre pendant que vous le glissez. Au-dessus d'un autre widget, il se met contre le bord de celui-ci le plus proche : lâché près de son bord gauche ou droit, les deux se placent côte à côte, dans les colonnes libres de ce côté si elles sont assez larges, sinon en se partageant la largeur de la rangée (chacun garde sa largeur minimale ; une rangée sans place le reçoit en dessous) ; près de son bord haut ou bas, il forme une nouvelle rangée au-dessus ou en dessous. Au-dessus d'un espace vide, il remplit l'espace libre de cette rangée, à côté de ses voisins. Lâché de nouveau sur sa propre place, il ne bouge pas. Tirer le coin d'un widget déplace le bord qu'il partage avec son voisin, jusqu'à ce que ce voisin atteigne sa largeur minimale.

Certains widgets peuvent être connectés, pour que ce que l'un affiche, les autres l'affichent aussi. En mode édition, un widget connectable porte un nœud sous son nom : **Action**, **Indice** ou **Instrument**. Glissez le nœud sur un autre widget : ceux qui peuvent recevoir la connexion sont encadrés, les autres assombris. Un fil relie alors les deux widgets, et la **✕** en son milieu les déconnecte. Les widgets connectés forment un groupe, signalé hors du mode édition par un trait de la couleur du groupe en haut de chacun.

- **Action** : Profil de la société, États financiers, Actionnariat et initiés, Avis des analystes, Actualités d’un titre et Bêta et risque affichent la même action. Les listes (Plus fortes variations, Carte thermique des actions, Explorateur d’industries, Calendrier des sociétés, Scanner de signaux, Comparaison de performances, Trading de paires, Fondamentaux comparés, Fonds 13F, Transactions du Congrès) ont un nœud marqué **→** : un clic sur l'un de leurs tickers affiche cette action dans le groupe.
- **Indice** : Performance des secteurs et Carte thermique des actions affichent le même indice.
- **Instrument** : Saisonnalité, Liquidité et Calculateur de risque affichent la même paire ou matière première.

Le widget dont on tire le nœud donne son choix à l'autre.

La **✕** d'un onglet le supprime avec ses widgets au second clic. Les cinq derniers onglets supprimés sont gardés : l'icône de sauvegarde en bas à droite de la liste du **+** les affiche, et un clic en rétablit un tel qu'il était, sous-onglets et widgets compris.

En plus des panneaux des autres onglets, quatre sections ont leurs propres widgets :

- **Actions** : indices US, performance et poids des secteurs, plus fortes variations, carte thermique des actions, explorateur d'industries, calendrier des sociétés (résultats, dividendes, divisions, introductions en bourse), horaires des bourses mondiales et, pour une action, son profil, ses états financiers, son actionnariat et ses initiés, l'avis des analystes, ses actualités, ainsi que les fondamentaux de plusieurs sociétés comparés. Les cours viennent de Nasdaq, en différé ; les états financiers des déclarations EDGAR de la SEC.
- **Quant** : comparaison de performances, trading de paires (cointégration, demi-vie, z-score), bêta et risque face à une référence, et un scanner de signaux sur les membres d'un indice (RSI, séries, gaps, plus hauts et plus bas sur 52 semaines).
- **Investisseurs** : les portefeuilles 13F d'une cinquantaine d'investisseurs connus et d'institutions, leurs mouvements et les actions qu'ils achètent et vendent ; et les transactions d'actions déclarées par les membres de la Chambre des représentants. Le widget 13F demande votre nom et votre e-mail pour la SEC, saisis dans [Sources](help:sources).
- **Économie US** : une soixantaine de séries FRED par thème, qui demandent une clé FRED gratuite saisie dans [Sources](help:sources) ; et le sentiment crypto : l'indice Fear & Greed, la capitalisation totale, la dominance du bitcoin et l'indice de saison des altcoins.

### Se déplacer

Un clic sur un onglet principal vous ramène au dernier sous-onglet que vous y avez ouvert : vous pouvez ainsi passer d'un graphique au calendrier sans perdre votre place. Au lancement suivant, Deepwater rouvre la page que vous avez quittée.

### Le comportement des pages

Une page est construite à votre première visite, puis conservée telle quelle : y revenir est immédiat, et votre sélection, votre défilement et vos filtres sont toujours là. Tant qu'elle est masquée, elle met en pause ses minuteries et ses animations, qu'elle reprend à votre retour.

Certaines pages ont besoin de dizaines de requêtes avant d'être remplies. Pour vous éviter l'attente, Deepwater les prépare en arrière-plan, l'une après l'autre, environ quatre secondes après le lancement : **Vue d'ensemble**, **Heatmap technique**, **Taux**, **Macro**, **Heatmap fondamentale**, **Récap des sessions**, **Vue des marchés** et **Recherche bancaire**. Si vous en ouvrez une avant son tour, ses requêtes passent en tête de file.

Changer de langue ou de thème reconstruit toutes les pages, puis rouvre celle où vous étiez.

### Petits écrans

Sur ordinateur, la fenêtre descend jusqu'à 1,024 × 600 et les pages réorganisent leurs panneaux en conséquence. Sur téléphone, l'en-tête tient sur une seule ligne : **☰** ouvre un menu avec tous les onglets et sous-onglets, suivi du nom de la page courante, de l'heure, du **?** et de l'engrenage. **MODIFIER**, en haut de ce menu, est le même mode édition : un **✕** sur chaque ligne la masque, et **+ ONGLETS MASQUÉS** liste ce qui est masqué pour le remettre.

## Raccourcis clavier

Quelques raccourcis fonctionnent partout dans l'application ; les pages qui ont les leurs, comme [Graphiques](help:charts), les donnent dans leur chapitre. Sous Windows, Ctrl remplace ⌘ partout où cette documentation l'écrit. Les touches ci-dessous sont celles par défaut : [Options › Raccourcis](help:start#raccourcis) les change.

| Touches | Effet |
|---|---|
| ⌘1 … ⌘9 | Ouvre le 1er au 9e onglet principal affiché, sur son premier sous-onglet affiché (⌘0 remet le zoom à sa taille réelle ; sur iPad, il ouvre le dixième onglet) |
| ⌘] et ⌘[ | Sous-onglet affiché suivant et précédent de l'onglet courant |
| ⌘B | Divise la fenêtre en deux : une deuxième page s'ouvre sur la moitié droite (voir plus bas) |
| ⌘Q | Quand la fenêtre est divisée, ferme la moitié encadrée ; sinon, quitte Deepwater |
| ⌘W | Sur un onglet à vous, ouvre le volet des widgets (en mode édition) ou le ferme |
| ⌘M | Ouvre la fenêtre Claude, pour discuter avec Claude des marchés et de la page affichée (voir [Claude](help:claude)) ; la ferme quand elle a le focus |
| ⌘⇧S | Capture les zones choisies pour la page affichée dans la dernière note ouverte (la première fois sur une page, le sélecteur de zone s'ouvre d'abord ; voir [Notes › Captures d'écran](help:notes#captures%20d'ecran)). Ordinateurs seulement |
| ⌘⇧A | Ouvre le sélecteur de zone : choisit ce que ⌘⇧S capture sur cette page |
| ⌘, | Options |
| F1 ou ⌘? | Cette documentation, ouverte au chapitre de l'onglet courant |

### Vue divisée

⌘B (**Présentation › Diviser la vue** dans la barre de menus de macOS) affiche deux pages côte à côte : celle où vous êtes reste à gauche, et la moitié droite s'ouvre sur la dernière page que vous avez quittée, ou sinon sur la suivante dans l'en-tête. Un fin liseré encadre la moitié où vous travaillez : l'en-tête, les onglets, ⌘1 … ⌘9, ⌘[ ⌘] et les liens d'une page ne changent que cette moitié, et un clic dans l'autre moitié y déplace le cadre. Choisir la page déjà affichée dans l'autre moitié échange les deux. ⌘Q ferme la moitié encadrée et l'autre prend toute la fenêtre ; avec une seule page, ⌘Q quitte comme d'habitude. Une fenêtre de moins de 1 280 points de large n'affiche que la moitié encadrée jusqu'à ce qu'elle soit élargie, et la division n'est pas gardée d'un lancement à l'autre.

## Options

L'engrenage ouvre les options, tout comme ⌘, et, sur macOS, **Deepwater › Réglages…** dans la barre de menus. Chaque changement s'applique tout de suite et est enregistré ; Échap ferme la fenêtre.

### Langue

L'interface, cette documentation comprise, existe en anglais et en français. Quelle que soit la langue, les nombres gardent le format 1,234.56 auquel les traders sont habitués ; seuls les dates et les noms de jours et de mois suivent votre choix.

### Thème

Dix thèmes recolorent toute l'application. Chaque carte montre un aperçu de ses couleurs, et la survoler en donne une courte description.

| Thème | Type | Aspect |
|---|---|---|
| Deepwater | Par défaut | Noir chaud, accents ambrés, cyan à la hausse et corail à la baisse |
| Braise | Sombre | Charbon chaud aux accents dorés |
| Abysse | Sombre | Bleu des grands fonds aux accents aqua |
| Jade | Sombre | Vert sombre aux accents jade |
| Oxyde | Sombre | Bruns rouille avec un accent rouge orangé |
| Nova | Sombre | Violet nuit aux accents lavande |
| Bloomberg | Sombre | Noir pur, texte ambré et accents blancs |
| Glacier | Clair | Blanc glacier aux accents bleus |
| Dune | Clair | Sable aux accents orange brûlé |
| Sakura | Clair | Rose poudré aux accents rose vif |

### Menu

**CLASSIQUE** est l'en-tête habituel : les onglets en haut, repliés dans le menu **☰** quand la fenêtre devient trop étroite ou sur un téléphone (voir [Petits écrans](help:start#petits%20ecrans)). **ACCORDÉON** garde cet en-tête compact et son menu **☰** quelle que soit la taille de la fenêtre : une seule ligne avec le nom de la page, et tous les onglets et sous-onglets dans le menu qui s'ouvre depuis la gauche. Échap ou un clic à côté du menu le ferme. On masque alors des onglets avec **MODIFIER** en haut du menu. Un téléphone a toujours le menu **☰** : le choix n'y est pas proposé.

### Raccourcis

Chaque raccourci du tableau plus haut peut prendre d'autres touches. Cliquez sur une touche, puis appuyez sur la nouvelle combinaison : elle remplace l'ancienne tout de suite. **+** ajoute une touche à une action (trois au plus), **✕** en retire une, **↺** rétablit les touches de l'action, et **TOUT RÉTABLIR** toutes celles par défaut. Échap annule une touche en cours d'enregistrement. Une touche qu'avait une autre action passe à la nouvelle, et la ligne dit quelle action l'a perdue. Un raccourci demande ⌘, ⌃ ou ⌥ (Ctrl ou Alt sous Windows), sauf une touche de fonction, pour que la saisie dans un champ n'en déclenche jamais ; les touches du système, comme copier, coller, annuler ou masquer, ne peuvent pas être prises. Sur macOS, la barre de menus affiche les nouvelles touches à côté de ses éléments. Les raccourcis propres à une page, comme les lettres qui ouvrent la recherche de symbole dans Graphiques, ne font pas partie des raccourcis. Sur un téléphone, qui n'a pas de clavier, la section n'apparaît pas.

### Presets

Un preset garde, sous le nom de votre choix, les onglets et sous-onglets affichés et masqués, les filtres des pages (pays et impacts du calendrier, filtres de Squawk et du fil d'actualités, catégories, période et ordre de la Vue des marchés, pastilles de la Heatmap technique, COT, sentiment retail, saisonnalité, couches de Géo, séries de Données macro…) et le suivi. Tapez un nom puis **ENREGISTRER** ou Entrée ; si un preset porte déjà ce nom, le bouton devient **REMPLACER**. **CHARGER** remet un preset tout de suite : l'en-tête et les pages sont reconstruits avec ses réglages, et s'il masque la page où vous êtes, Deepwater passe à la suivante qui est affichée. **SUPPRIMER** demande un second clic, **CONFIRMER**, avant de retirer le preset. Le thème, le zoom, la langue, le menu et les raccourcis ne font pas partie d'un preset.

## Mises à jour

**Les mises à jour sont désactivées pour le moment :** Deepwater n'a aucun dépôt à consulter, il ne demande donc de nouvelle version à personne et n'en annonce aucune. La suite de cette section décrit leur fonctionnement une fois un dépôt réglé.

Deepwater cherche lui-même les nouvelles versions : une fois au lancement, puis en restant connecté à un service de notification qui annonce chaque nouvelle publication, si bien qu'une version publiée pendant que l'app est ouverte apparaît en quelques secondes. Il ne vérifie jamais à intervalles réguliers. Les versions viennent des publications du projet sur GitHub, construites pour toutes les plateformes à la fois.

Quand une version est disponible, l'icône de mise à jour de l'en-tête (une flèche vers un plateau, à gauche du **?**) passe à l'ambre avec un point. Un clic ouvre la fenêtre de mise à jour : la version que vous avez, la nouvelle, et ce qu'elle change. **Vérifier maintenant** relance la recherche à tout moment.

Sur Mac, **Installer et redémarrer** télécharge la nouvelle version, la vérifie, la met à la place de celle qui tourne et la relance ; si Deepwater tourne depuis un dossier de compilation, la nouvelle version va dans Applications. Sous Windows, le même bouton télécharge l'installateur, qui se lance une fois Deepwater fermé : Windows demande votre autorisation, puis Deepwater redémarre. Si Claude Desktop utilise Deepwater, son lien est fermé pendant l'installation : quittez ensuite complètement Claude Desktop et rouvrez-le pour retrouver les outils de Deepwater. Un téléchargement continue si vous fermez la fenêtre, et l'icône en montre la progression.

Une app d'iPhone ou d'iPad ne peut pas installer elle-même une nouvelle version. La fenêtre y indique qu'une version est disponible et **Ouvrir la page de la version** y mène, pour la réinstaller avec Sideloadly ou AltStore ; avec TestFlight, les mises à jour arrivent toutes seules.

La recherche de mises à jour utilise deux sources listées dans l'onglet [Sources](help:sources), GitHub et ntfy.sh ; les couper là l'arrête.

## Lire les écrans

Dans le thème par défaut, le cyan signifie hausse, long, positif ou appétit pour le risque, et le rouge corail baisse, short, négatif ou aversion au risque. L'ambre marque les titres, l'onglet actif et les données en direct.

Un badge **● LIVE** indique que la donnée arrive en continu ou qu'elle est fraîche. Quand il passe au gris et affiche **STALE** ou **OFFLINE**, la source ne répond plus depuis un moment et la page montre la dernière donnée reçue.

Les heures suivent l'horloge de votre ordinateur, sauf quand une page indique autre chose, par exemple l'heure UTC ou l'heure locale d'une place. Un **ⓘ** après le titre d'un panneau l'explique au survol.

## Données et clés

Deepwater lit des sources publiques : banques centrales, instituts statistiques, places de marché et fils d'actualité. La plupart ne vous demandent rien. Quelques-unes réclament une clé gratuite ou un compte, à saisir dans l'onglet [Sources](help:sources), qui montre aussi l'état de chaque source et permet de couper celles que vous voulez.

Tout ce que Deepwater enregistre, de votre journal et des archives de marché aux faits économiques, modèles et réglages, reste sur cet ordinateur.

Un marché fermé affiche simplement son dernier prix. Week-ends, jours fériés et séances de nuit ne sont pas des erreurs.

## Utiliser cette documentation

Les chapitres sont listés à gauche, le texte occupe le centre, et la colonne de droite montre les sections du chapitre en surlignant celle que vous lisez ; un clic sur une section y mène. Les liens du texte ouvrent d'autres chapitres.

Pour chercher, tapez dans le champ en haut à gauche ou appuyez sur ⌘F. La casse et les accents sont ignorés, et la liste des chapitres indique combien de résultats chacun contient. Entrée ou ↓ passe au résultat suivant, et continue dans le chapitre suivant quand celui-ci est épuisé ; Maj+Entrée ou ↑ revient en arrière.

La fenêtre suit la fenêtre principale quand vous la déplacez ou la redimensionnez, et vous pouvez la déplacer par sa ligne de titre. Échap ou × la ferme.

## Les chapitres

[Global](help:global) donne la vue d'ensemble : panorama des marchés, récaps de session et heures de marché. [Actualités](help:news) couvre le calendrier économique, le fil d'actualités, la recherche bancaire et le fil Squawk. [Économie](help:economy) rassemble le globe macro et les taux des banques centrales, et [Positionnement](help:positioning) montre comment se placent les traders particuliers, le rapport COT et les banques, ainsi que le sentiment de risque.

[Marchés](help:market) suit les prix en direct et les interprète : vue des marchés, saisonnalité, heatmaps fondamentale et technique, liquidité. [Graphiques](help:charts) est le terminal graphique, avec indicateurs, flux d'ordres, testeur de stratégies et trading fictif. [Compte](help:account) contient votre track record et le calculateur de risque.

Enfin, [Data](help:data) montre les faits économiques et les barres de marché que Deepwater enregistre, [IA](help:ai) réunit modèles de langage, agents et apprentissage automatique, et [Sources](help:sources) liste chaque source de données avec son état et ses clés.
