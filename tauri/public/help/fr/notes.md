# Notes

L'onglet Notes contient vos propres notes, écrites bloc par bloc : des paragraphes stylés et mis en forme comme dans Apple Notes (titres, listes, listes de tâches, gras, surlignage, liens) et des dessins faits à la souris, au stylet ou au doigt. Tout reste sur cet ordinateur, dans le dossier de données de Deepwater, et la sauvegarde quotidienne le copie avec le reste.

## Les dossiers

Sur une fenêtre large, les notes prennent trois colonnes, comme dans Apple Notes : les dossiers, la liste des notes, la note. Sur une fenêtre plus étroite, les dossiers prennent la place de la liste (**‹** au-dessus de la liste y mène), et sur un téléphone chacun prend toute la largeur à tour de rôle.

- **Toutes les notes** montre toutes les notes. **+ DOSSIER** crée un dossier et vous laisse le nommer ; **⋯** à côté d'un dossier (ou un clic droit) propose **Nouveau dossier dedans**, **Renommer** et **Supprimer le dossier**. Un dossier supprimé emporte les dossiers qu'il contient, et ses notes vont dans Supprimées récemment (un second clic confirme, en disant combien).
- **Supprimées récemment** apparaît dès qu'une note est supprimée : les notes y restent 30 jours, chacune indiquant combien de jours il lui reste, puis partent pour de bon. Ouvrez-en une pour la lire (elle ne peut pas y être modifiée) : **RESTAURER** la remet dans son dossier (au premier niveau si son dossier n'existe plus), **SUPPRIMER MAINTENANT** la supprime pour de bon. **VIDER** les supprime toutes pour de bon (un second clic confirme).
- **TAGS** liste tous les #tags de vos notes. Un clic montre les notes qui ont ce tag ; cliquez d'autres tags pour voir les notes qui les ont tous, et cliquez de nouveau un tag pour le retirer.

## La liste

- Le champ de **recherche** trouve les notes qui contiennent tous les mots tapés, dans leur titre ou leur texte, sans tenir compte des accents ni des majuscules ; les mots trouvés s'affichent sous chaque note. Dans Supprimées récemment, il cherche parmi les notes supprimées. **Échap** ou **✕** l'efface.
- Les notes **épinglées** viennent en premier. Les autres sont groupées par date : Aujourd'hui, Hier, 7 jours précédents, 30 jours précédents, puis par mois, et par année avant celle-ci. **↕** trie par date de modification (par défaut), date de création ou titre.
- Chaque note montre son titre, sa date (l'heure aujourd'hui, le jour dans la semaine écoulée) et sa première ligne de texte ; hors d'un dossier, le dossier où elle se trouve.
- **⋯** à côté d'une note (ou un clic droit) propose **Épingler** ou **Désépingler**, **Déplacer vers…** (un dossier, ou Notes sans dossier) et **Supprimer**, qui l'envoie dans Supprimées récemment. Le même menu propose **Verrouiller la note** (ou **Retirer le verrou**) et, sur un ordinateur, **Exporter en Markdown…**, **Exporter en PDF…** et **Imprimer…**. Une note verrouillée affiche un 🔒 et « Verrouillée » au lieu de sa première ligne. Le même menu est sous **⋯** dans la barre au-dessus d'une note ouverte. À la souris, faites glisser une note sur un dossier pour l'y ranger, sur Toutes les notes pour la sortir de son dossier, ou sur Supprimées récemment pour la supprimer.
- **+ NOUVELLE NOTE** commence une note dans le dossier affiché et place le curseur dans son titre ; parmi les notes de certains tags, la nouvelle note commence par ces tags. La note ouverte, et le dossier ou les tags affichés, sont rouverts la fois suivante.

## Écrire

Une note est un titre et des blocs dessous. Chaque note est enregistrée une demi-seconde après une modification ; la barre au-dessus indique quand elle a été modifiée pour la dernière fois.

- **Entrée** crée un nouveau paragraphe sous celui où vous êtes (le texte après le curseur le suit) ; **Maj+Entrée** passe à la ligne dans le même paragraphe.
- **Retour arrière** au début d'un paragraphe remet d'abord un titre, un élément de liste ou une citation en texte, puis retire son retrait, puis le joint au paragraphe du dessus ; un paragraphe vide disparaît, le premier aussi quand d'autres suivent.
- **↑** au début d'un paragraphe et **↓** à sa fin passent au paragraphe du dessus ou du dessous ; **Entrée** dans le titre passe au premier paragraphe.
- **/** tapé dans un paragraphe vide liste les types de bloc (texte, titres, listes, liste de tâches, citation, monospace, dessin) en lequel le transformer ; continuez à taper pour réduire la liste (« /int » pour Intertitre), choisissez à la souris ou avec ↑ ↓ et **Entrée** ; **Échap** ferme la liste.
- **⌘Z** annule la dernière modification (la frappe s'annule par rafale), **⌘⇧Z** la rétablit (Ctrl+Z, Ctrl+Maj+Z ou Ctrl+Y sous Windows et Linux).
- Un clic sous le dernier bloc écrit un nouveau paragraphe.
- Un mot qui commence par **#** est un tag (#risque, #eurusd) : il s'affiche en couleur, et **⌘-clic** (Ctrl-clic) dessus montre les notes qui ont ce tag.

## Styles

Comme dans Apple Notes, chaque paragraphe a un style : **Titre**, **Intertitre**, **Sous-titre**, **Texte**, **Monospace** (du code, des chiffres en colonnes), **Citation**, un élément de **liste à puces**, **à tirets** ou **numérotée**, ou de **liste de tâches**. Changez-le avec **Aa** dans la barre au-dessus de la note (sur un téléphone, le moyen de le faire sans clavier), avec **/**, avec **⋮⋮ › Transformer en**, ou au clavier :

| Style | Touches (Ctrl au lieu de ⌘ sous Windows et Linux) | Tapé au début d'un paragraphe |
|---|---|---|
| Titre / Intertitre / Sous-titre | ⌘⇧T / ⌘⇧H / ⌘⇧J | `# ` / `## ` / `### ` |
| Texte | ⌘⇧B | |
| Monospace | ⌘⇧M | ` ``` ` |
| Liste à puces / à tirets / numérotée | ⌘⇧7 / ⌘⇧8 / ⌘⇧9 | `* ` / `- ` / `1. ` |
| Liste de tâches | ⌘⇧L (ou ☑ dans la barre) | `[] ` |
| Citation | | `> ` |

- **Tab** et **Maj+Tab** mettent un paragraphe en retrait et retirent le retrait (six niveaux) ; une liste numérotée compte chaque niveau à part.
- Dans une liste, **Entrée** crée l'élément suivant, et **Entrée** sur un élément vide sort de la liste (d'un niveau d'abord s'il est en retrait). Après un titre, **Entrée** revient au texte. Dans un bloc monospace, **Entrée** passe à la ligne, et **Entrée** sur sa dernière ligne vide en sort.
- Un élément de liste de tâches se coche d'un clic sur son cercle, ou avec **⌘⇧U**. Un élément coché descend sous ceux qui ne le sont pas encore. **⋮⋮** sur un élément propose **Tout décocher**, **Supprimer les éléments cochés**, et **Les éléments cochés descendent**, qui active ou désactive ce déplacement.
- Un titre se replie : le chevron à côté (au survol) cache tout ce qui le suit jusqu'au prochain titre aussi grand ou plus grand, et **…** après le titre signale que quelque chose est caché. Un titre replié se déplace avec sa section.

## Mise en forme

Sélectionnez du texte : une barre au-dessus propose **B** gras (⌘B), *I* italique (⌘I), U souligné (⌘U), S barré (⌘⇧X), cinq couleurs de surlignage (⌀ retire le surlignage) et 🔗 un lien (⌘K). Les mêmes touches pressées sans sélection s'appliquent à ce que vous tapez ensuite.

- **⌘K** demande l'adresse du lien ; un simple « example.com » devient https://example.com. Avec le curseur dans un lien, une barre sous lui montre l'adresse avec **OUVRIR**, **MODIFIER** et **RETIRER** ; **⌘-clic** (Ctrl-clic) ouvre un lien tout de suite. Taper juste après un lien ne l'allonge pas.
- Un lien collé sur du texte sélectionné en fait un lien.
- Un collage depuis une page web, un document ou une autre note garde ses titres, listes, citations, gras, italique, souligné, barré et liens, et laisse le reste (polices, couleurs, images). Des lignes de texte brut collées dans une liste deviennent des éléments de cette liste.

## Les blocs

À côté d'un bloc, quand le pointeur le survole (toujours sur un appareil tactile), **+** ajoute un bloc dessous (de n'importe quel style, ou un dessin), et **⋮⋮** le déplace : faites-le glisser vers le haut ou le bas (une ligne montre où il va), ou cliquez dessus pour **Monter**, **Descendre**, **Transformer en** et **Supprimer**. Un dessin a aussi **✕ SUPPRIMER** au bout de ses outils. Après la suppression d'un bloc, **ANNULER** en bas de la note le remet à sa place pendant 8 secondes (un paragraphe vide part sans).

## Les tableaux

**/tableau**, **+ › Tableau** ou **▦** dans la barre au-dessus de la note ajoute un tableau de trois lignes et trois colonnes. Chaque cellule est du texte mis en forme, comme un paragraphe (gras, italique, surlignage, liens).

- **Tab** passe à la cellule suivante, **Maj+Tab** à la précédente ; **Tab** dans la dernière cellule ajoute une ligne. **Entrée** fait une nouvelle ligne dans la cellule. **↑** au début d'une cellule et **↓** à sa fin vont à la cellule du dessus ou du dessous, et sortent du tableau en haut et en bas.
- Avec le curseur dans le tableau, une barre au-dessus propose **LIGNE ▾** (ajouter une ligne au-dessus ou en dessous, la monter ou la descendre, la supprimer), **COLONNE ▾** (de même pour les colonnes), **EN-TÊTE** (la première ligne en gras, sur un fond ombré) et **✕ SUPPRIMER**. Ils agissent sur la cellule où est le curseur.
- Ce que vous collez dans une cellule reste dans la cellule, ses paragraphes en lignes.

## Images et PDF

Une note peut contenir des images (PNG, JPEG, GIF, WebP) et des PDF, de 25 Mo chacun au plus. Joignez-les avec **/image**, **+ › Image ou PDF** ou **▣** dans la barre (une fenêtre de fichiers s'ouvre ; vous pouvez en choisir plusieurs), collez-les, ou déposez-les sur la note depuis le Finder ou l'Explorateur : une ligne montre où ils iront. Une image collée ou jointe avec le curseur dans un paragraphe coupe le paragraphe à cet endroit.

- Une image s'affiche à sa propre taille, au plus aussi large que la note. Faites glisser la poignée ronde de son coin en bas à droite pour l'agrandir ou la réduire ; un clic la montre en entier par-dessus la fenêtre (**Échap** la ferme).
- Un PDF s'affiche comme une carte avec sa première page, son nom et sa taille. Un clic le lit dans Deepwater, toutes ses pages ; **↗** l'ouvre dans la visionneuse du système (sur un ordinateur).
- **✕** sur une image ou un PDF le supprime (**ANNULER** le remet pendant 8 secondes). Les fichiers sont gardés dans le dossier de données de Deepwater, avec la note, et partent avec elle quand elle est supprimée pour de bon.

## Captures d'écran

Sur un ordinateur, **⌘⇧S** (Ctrl+Maj+S sous Windows et Linux) prend en image une partie de la page affichée et l'ajoute à la fin de la dernière note que vous avez ouverte, comme une image que vous pouvez redimensionner comme les autres. Le tiroir latéral s'ouvre sur cette note, le curseur sous l'image, prêt pour votre commentaire, et un message nomme la note. Si cette note est dans Suppressions récentes ou verrouillée, ou si vous n'en avez jamais ouvert, une nouvelle note est créée, au nom de la page.

- **⌘⇧A** (Ctrl+Maj+A) choisit ce qui est capturé. La fenêtre s'assombrit et la zone sous le pointeur est encadrée et nommée, comme lorsque vous partagez une fenêtre en visioconférence : les graphiques, tableaux et panneaux de la page, et sur certaines pages (les résultats d'IA › ML, Global › Vue d'ensemble, Économie › Taux, les widgets de vos propres onglets) leurs parties nommées. **↑** / **↓** ou la molette passent à la zone plus grande ou plus petite autour du pointeur. Un clic capture cette zone ; **Maj+clic** ajoute des zones (un numéro montre leur ordre) et un clic ou **Entrée** les capture toutes ; un glisser trace un rectangle libre (avec Maj, il s'ajoute aux autres). **Échap** annule.
- Plusieurs zones donnent une seule image : les zones seules, dans leur ordre sur la page, côte à côte quand elles l'étaient, avec un petit espace ; ce qui se trouve entre elles est laissé de côté.
- Le choix est retenu pour chaque sous-onglet, d'un lancement à l'autre : ensuite, **⌘⇧S** capture aussitôt les mêmes zones. Si l'une d'elles n'est plus là (un panneau fermé, un autre entraînement affiché), le sélecteur se rouvre. Un rectangle libre garde sa place par rapport à la page quand la fenêtre change de taille.
- L'image est exactement ce que montre l'écran, à sa résolution : graphiques, globe et textes tels qu'ils sont dessinés. Une zone en partie hors de vue est amenée à l'écran pour l'image, puis le défilement est remis comme avant. Le tiroir latéral s'écarte pendant la capture. En vue partagée, les zones sont celles de la moitié encadrée.
- Les deux touches se changent dans [Options › Raccourcis](help:start#raccourcis). Pas de capture d'écran sur un téléphone ni une tablette.

## Liens entre notes

Tapez **>>** pour faire un lien vers une autre note : les notes sont listées, la dernière modifiée en premier, et ce que vous tapez ensuite réduit la liste aux titres qui le contiennent. **↑ ↓** et **Entrée** (ou un clic) écrivent un lien avec le titre de la note ; quand aucune note n'a le titre tapé, **+ Nouvelle note « … »** en crée une, dans le même dossier, et y fait le lien. **Échap** ferme la liste et laisse ce que vous avez tapé.

- Un clic sur un lien vers une note ouvre cette note. Avec le curseur dedans, la barre en dessous dit vers quelle note il va, avec **OUVRIR**, **MODIFIER** et **RETIRER**.
- Quand une note liée est renommée, le texte du lien suit la prochaine fois que la note qui contient le lien est ouverte. Un lien vers une note supprimée pour de bon est barré.

## Rechercher dans la note

**⌘F** (Ctrl+F) ou **⌕** dans la barre cherche du texte dans la note, dans ses paragraphes et ses tableaux, sans tenir compte des majuscules ni des accents (« ete » trouve « Été ») ; un texte sélectionné est cherché tout de suite. Chaque endroit trouvé est surligné et la barre les compte : **Entrée** ou **⌘G** va au suivant, **Maj+Entrée** ou **⌘⇧G** au précédent, et une section repliée qui en contient un s'ouvre. **⇄** (ou **⌘⌥F**) affiche **Remplacer par** : **REMPLACER** change l'endroit affiché, **TOUS** les change tous d'un coup (un seul **⌘Z** les annule tous). **Échap** ferme la barre et laisse le curseur sur l'endroit affiché.

## Calculs

Comme dans Notes d'Apple, une ligne qui se termine par **=** affiche son résultat juste après, en gris : « 12 * 3 = » affiche 36. Cela marche dans toutes les lignes de la note : paragraphes, blocs à chasse fixe et cellules de tableau. Le résultat ne fait pas partie de votre texte tant que vous ne le prenez pas : **Tab** à la fin de la ligne, ou un clic sur le résultat, l'écrit (dans un tableau, **Tab** ailleurs passe toujours à la cellule suivante). Les résultats suivent vos modifications au fil de la frappe.

- **Variables :** une ligne « nom = valeur » (« taux = 4.5% », « prix = 1,200 », « total = prix * 3 ») définit un nom utilisable sur les lignes en dessous, partout plus bas dans la note ; une ligne plus loin avec le même nom le change à partir de là. « total = prix * 3 = » le définit et affiche sa valeur. La note est lue dans l'ordre : les paragraphes de haut en bas, et les cellules d'un tableau ligne par ligne, de gauche à droite ; un nom défini dans une cellule est donc connu dans les cellules qui la suivent et dans les paragraphes sous le tableau.
- **Ce qu'il connaît :** + − × ÷ (ou * et /), ^ (puissances), les parenthèses, % (« 200 + 10% » vaut 220, « 200 * 10% » vaut 20), ° pour les degrés (« sin(30°) »), ! (factorielle), √, les constantes π (ou pi) et e, et les fonctions sqrt (ou racine), ln, log (aussi log(x, base)), sin, cos, tan (en radians), asin, acos, atan, exp, abs, round (round(x, 2) pour deux décimales), floor, ceil, min, max et avg (ou moy). « 2x » et « 3(1 + 2) » sont des multiplications. Un $, €, £ ou ¥ est ignoré, et revient dans le résultat quand la ligne n'utilise que celui-là.
- **Les nombres** s'écrivent comme partout dans Deepwater, quelle que soit la langue : « 1,234.5 », avec un point pour les décimales. Une virgule suivie d'exactement trois chiffres sépare les milliers ; toute autre virgule sépare les valeurs d'une fonction (« max(1, 2) »). Les résultats sont écrits de la même façon, arrondis à 12 chiffres significatifs.
- Une ligne de mots terminée par « = » n'affiche rien.

## Dessiner

Un bloc de dessin est une feuille à grille pointillée. Sa barre d'outils contient les cinq couleurs et les trois épaisseurs du stylo (le même stylo pour tous les dessins), **GOMME**, qui enlève chaque trait qu'elle touche, **↶**, qui annule la dernière modification (aussi ⌘Z, Ctrl+Z sous Windows et Linux, une fois que vous avez dessiné), et **EFFACER**, qui vide la feuille (↶ la ramène). La barre sous la feuille change sa hauteur quand vous la faites glisser.

Un dessin garde sa forme quelle que soit la largeur de la fenêtre : sur un téléphone, c'est le même dessin, en plus petit. Sur un appareil tactile, le doigt fait défiler la note jusqu'à ce que vous touchiez **✎ DESSINER** ; le doigt dessine alors, jusqu'à **OK**.

**Les formes, comme dans Notes d'Apple :** gardez le stylo immobile une demi-seconde à la fin d'un trait, et une ligne, une flèche, un rectangle, un triangle, un cercle ou une ellipse approximatifs deviennent nets (une ligne suit encore le stylo jusqu'à ce que vous le leviez). Avec **FORMES** activé, tout trait qui ressemble à l'un d'eux devient net quand vous levez le stylo. Une forme nette est un trait ordinaire : la gomme, le lasso et ↶ la traitent comme les autres.

**RÈGLE** pose une règle sur le dessin : faites-la glisser pour la déplacer, tournez-la par sa poignée ronde, ou avec deux doigts sur un écran tactile ; son angle s'affiche en son milieu, et 0°, 15°, 30°, 45°… accrochent quand elle tourne. Un trait commencé contre son bord est une ligne droite le long de la règle. **LASSO** sélectionne des traits : entourez-les d'une boucle (ou touchez-en un), puis faites glisser l'intérieur du cadre pointillé pour les déplacer, choisissez une couleur ou une épaisseur pour changer les leurs, **⧉** (⌘D) pour les dupliquer, **⌫** pour les supprimer ; **⌘A** sur le dessin sélectionne tous les traits, **Échap** aucun. ↶ annule chacune de ces modifications.

## Notes verrouillées

Comme dans Apple Notes, une note peut être verrouillée par un mot de passe : **⋯ › Verrouiller la note**. Un seul mot de passe verrouille toutes vos notes verrouillées.

- La première fois, Deepwater vous demande de choisir le mot de passe (saisi deux fois) et un indice. **Si vous oubliez le mot de passe, vos notes verrouillées ne pourront plus être ouvertes : personne, pas même Deepwater, ne peut le retrouver.** L'indice ne peut pas être le mot de passe.
- Le texte, les tableaux, les dessins, les images et les PDF joints d'une note verrouillée sont chiffrés sur cet ordinateur (Argon2id et XChaCha20-Poly1305) ; le mot de passe lui-même n'est jamais enregistré. Son titre, ses dates, son épingle et son dossier ne sont pas chiffrés : la liste montre son titre avec un 🔒, et aucune ligne de son texte. La recherche et les #tags ne regardent pas dans les notes verrouillées.
- Ouvrir une note verrouillée affiche un cadenas à sa place, dans l'onglet Notes comme dans le tiroir latéral. Saisissez le mot de passe et appuyez sur **OK** : toutes les notes verrouillées s'ouvrent, jusqu'à ce que vous les verrouilliez, que Deepwater se ferme, ou après 15 minutes sans en utiliser une. Après trois mots de passe incorrects, l'indice s'affiche sous le champ.
- Une note verrouillée ouverte le signale dans une barre au-dessus d'elle ; **VERROUILLER** dans cette barre, ou **🔓 › Verrouiller maintenant** au-dessus de la liste, verrouille aussitôt toutes les notes verrouillées. Ce que vous écrivez dans une note verrouillée ouverte est enregistré chiffré.
- **⋯ › Retirer le verrou** enlève le verrou (le mot de passe est demandé d'abord si les notes sont verrouillées) : la note est de nouveau enregistrée sans chiffrement.
- **🔓 / 🔒 › Changer le mot de passe…** au-dessus de la liste demande l'ancien mot de passe, puis le nouveau et un nouvel indice. Toutes les notes verrouillées sont chiffrées de nouveau avec le nouveau mot de passe.
- Un PDF joint à une note verrouillée s'ouvre dans la note seulement, jamais dans une autre application (aucune copie non chiffrée n'est écrite).

## Exporter et imprimer

Sur un ordinateur, **⋯** à côté d'une note propose :

- **Exporter en Markdown…** : la note en fichier Markdown (.md), avec ses styles, listes, listes de contrôle, gras, italique, liens et tableaux. Une note avec des images ou des dessins est enregistrée dans un dossier qui contient le .md et ses images (les dessins en fichiers SVG) ; une note sans image donne le .md seul. Choisissez l'emplacement et le nom dans la fenêtre.
- **Exporter en PDF…** : la note mise en page proprement, en noir sur blanc, avec ses tableaux, images et dessins, enregistrée en fichier PDF paginé. Choisissez l'emplacement et le nom dans la fenêtre ; Deepwater y écrit lui-même le PDF, sans fenêtre d'impression. Le papier est celui du système : le format par défaut de votre Mac, celui de votre région sous Windows (A4, ou Letter aux États-Unis et au Canada), celui de votre langue sous Linux ; marges de 15 mm.
- **Imprimer…** : la même mise en page dans la fenêtre d'impression du système, pour l'imprimer sur papier (ou enregistrer un PDF depuis celle-ci).

Une note verrouillée s'exporte ou s'imprime une fois les notes ouvertes (le mot de passe est demandé d'abord). Les fichiers exportés ne sont pas chiffrés.

## Dans le tiroir latéral

Avec **Options › Général › TIROIR LATÉRAL** activé, une poignée **NOTES** dépasse du bord de la fenêtre sur toutes les pages. Un clic dessus fait glisser vos notes par-dessus la page, sur la dernière note ouverte, prête à écrire ; un second clic (ou Échap) les range. La poignée reste au bord de la fenêtre, ouvert ou fermé : les notes glissent dessous. Ce sont les mêmes notes que dans cet onglet : une modification faite à un endroit apparaît à l'autre. Faites glisser le bord intérieur du tiroir pour l'élargir ou le rétrécir. En mode édition (le crayon du header), saisissez la poignée et lâchez-la près du bord gauche ou droit : le tiroir se colle à ce côté.
