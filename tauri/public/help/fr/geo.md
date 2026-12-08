# Géo

L'onglet Géo place les matières premières sur une carte : d'où viennent celles du monde, ce qu'elles valent en ce moment, et les routes maritimes qui les transportent. Il a deux sous-onglets : **Geo**, d'où viennent les matières premières, la santé de leurs cultures et les routes maritimes qui les transportent, et **Historique**, le trafic maritime depuis 2019. Dans Geo, une barre latérale à gauche réunit les couches ; le globe occupe le reste de la page. Dans une fenêtre étroite tenue en hauteur, le globe passe en haut et la barre latérale dessous.

## Le globe

Faites glisser le globe pour le tourner, utilisez la molette (ou **+** et **−**) pour zoomer, et cliquez sur un point ou un losange pour en voir le détail dans la barre latérale. **▶** fait tourner le globe lentement et met en mouvement les tirets des routes maritimes ; appuyez de nouveau pour l'arrêter. **⟲** ramène la vue de départ, centrée sur l'Atlantique. Le globe ne bouge que tant que la page est à l'écran.

## Matières premières

Le panneau **MATIÈRES PREMIÈRES** liste les seize matières premières qui ont un prix en direct dans Marché › Markets Watch, en cinq groupes : énergie, métaux précieux, métaux industriels, céréales et bétail, matières tropicales. Chaque ligne donne le nombre de sites dessinés, le prix de son contrat à terme le plus proche (Yahoo Finance, la même cotation que Markets Watch) et sa variation du jour. Le pétrole brut affiche le Brent ; les produits raffinés, l'essence RBOB ; le détail d'un site montre tous les prix liés à sa matière (Brent et WTI, essence et fioul domestique).

Cliquez sur une ligne pour afficher ou masquer les sites de cette matière ; **TOUS** et **AUCUN** les basculent tous à la fois. Cliquez sur le nom d'un groupe (ÉNERGIE, MÉTAUX PRÉCIEUX…) pour masquer ou afficher tous les sites de ce groupe : sa case est pleine quand tous sont affichés, à moitié quand seuls certains le sont, avec leur nombre. Le ▾ au bout du nom d'un groupe replie ses lignes, pour raccourcir la liste ; ▸ les déplie. Ces deux choix sont conservés. Les points prennent la couleur de leur groupe.

Les sites sont les plus grands gisements de pétrole et de gaz, raffineries, mines et régions de culture de chaque matière. Chacun a une courte note et un lien vers la source qui a servi à le vérifier ; la liste et ses sources sont dans le fichier `geo/SOURCES.txt` de l'application. Deepwater n'affiche aucun chiffre de production que sa source ne donne pas.

## Santé des cultures

Le panneau **SANTÉ DES CULTURES** montre l'état des cultures des régions productrices, vu de l'espace. Pour chaque région, il donne l'indice hebdomadaire de santé de la végétation de la NOAA (**VHI**, de 0 à 100) des terres de la région sous cette culture, d'après les [NOAA STAR Vegetation Health Products](https://www.star.nesdis.noaa.gov/smcd/emb/vci/VH/vh_browse.php) : des satellites mesurent la verdure de la végétation (VCI) et la chaleur (TCI), chacune par rapport au plus bas et au plus haut vus dans cette semaine de l'année depuis 1982. Sous 40, les cultures souffrent (sécheresse ou chaleur), sous 20 sévèrement ; au-dessus de 60, elles sont en bonne santé. La NOAA publie chaque semaine environ six jours après sa fin ; aucune clé n'est nécessaire.

- La liste réunit les régions des matières premières affichées (maïs, blé, soja, café, sucre, cacao, coton), les plus stressées en premier. **Δ NORMALE** est l'écart à la moyenne de la même semaine dans toutes les années depuis 1982. Cliquez sur une ligne pour tourner le globe vers la région et ouvrir sa fiche.
- **Entourer les régions sur le globe** trace un anneau autour de chaque région productrice, de la couleur de sa santé : rouge pour le stress, ambre près de la normale, vert pour la bonne santé.
- La fiche d'une région ajoute sa semaine, sa place par rapport à la même semaine des années précédentes (**Meilleure que** n % d'entre elles), sa valeur quatre semaines et un an plus tôt, et les deux dernières années comparées à la normale de chaque semaine.

L'indice compte pendant la saison de culture. Entre la récolte et les semis, la terre est nue et une valeur basse dit peu de chose : le blé d'hiver en décembre, la Corn Belt américaine après la récolte. Il bouge souvent avant les rapports officiels sur les récoltes (USDA, CONAB), qui s'appuient sur le même genre de données satellitaires. Les régions d'élevage n'ont pas d'indice : la NOAA n'a pas de masque pour les pâturages.

## Transport maritime

Le panneau **TRANSPORT MARITIME** a trois couches :

- **Routes des porte-conteneurs** (bleu) et **Routes des pétroliers** (rouge) : les grandes routes des porte-conteneurs et des pétroliers de brut, comme Asie – Europe par Malacca et Suez ou par le cap de Bonne-Espérance, le transpacifique, le golfe Persique vers l'Asie de l'Est, l'Afrique de l'Ouest vers l'Europe et l'Asie. Deepwater les trace à partir de leurs points de passage habituels. Elles montrent où va le commerce, pas combien de navires y naviguent.
- **Détroits stratégiques** (losanges) : les détroits et canaux par lesquels le commerce doit passer, comme Ormuz, Malacca, Suez, Bab el-Mandeb, Panama, les détroits turcs et le cap de Bonne-Espérance. Cliquez sur l'un d'eux, sur le globe ou dans la liste sous l'interrupteur, pour y tourner le globe et lire ses chiffres de flux pétrolier et de trafic (de l'EIA et des autorités des canaux, avec leur année) et les routes tracées à travers lui.

Geo n'affiche pas les navires en direct : le nombre de navires passés par les détroits et les escales dans les ports, jour par jour, est dans le sous-onglet Historique.

## Historique

Le sous-onglet **Historique** montre l'évolution du trafic maritime depuis le 1er janvier 2019, jour par jour, d'après [IMF PortWatch](https://portwatch.imf.org) : le FMI et la UN Global Platform comptent les navires à partir de leurs messages AIS et publient chaque jour quelques jours plus tard. Aucune clé n'est nécessaire. La première visite lit tout (une quinzaine de secondes) ; les suivantes seulement les deux dernières semaines, au plus toutes les six heures.

- **PÉRIODE** : d'un mois à toutes les années depuis 2019. **MOYENNE 7 JOURS** lisse les écarts d'un jour à l'autre (le trafic d'un canal varie beaucoup d'un jour au suivant) ; **CHAQUE JOUR** montre les chiffres bruts.
- **DÉTROITS STRATÉGIQUES** : les 28 détroits et canaux de PortWatch, les plus fréquentés d'abord. Chaque ligne donne les navires passés le jour affiché et l'écart avec la moyenne du détroit sur la période. Cliquez sur l'un d'eux pour y tourner le globe, ouvrir son détail (navires par type ce jour-là) et afficher ses courbes ; cliquez-le de nouveau pour revenir à l'ensemble.
- **Le globe** : chaque détroit est un cercle aussi grand que son trafic du jour affiché, rouge quand il est nettement sous sa moyenne de la période, ambre quand il en est proche, vert quand il est nettement au-dessus. Un détroit fermé ou évité se voit tout de suite.
- **La barre de temps** : **▶** rejoue la période à un jour, une semaine (**1 SEM/S**) ou un mois (**1 MOIS/S**) par seconde ; le curseur choisit un jour. La date est à droite.
- **ESCALES DANS LE MONDE** : les escales d'une journée dans les 2 071 ports de PortWatch, par type de navire : porte-conteneurs, vraquiers, cargos classiques, rouliers et pétroliers, empilés. Les escales arrivent environ deux jours après les passages : leur dernier jour peut précéder le jour affiché.
- **PASSAGES** : la même chose pour le détroit choisi, ou les 28 additionnés quand aucun n'est choisi (un navire qui en franchit plusieurs est alors compté à chacun). Cliquez ou glissez dans une courbe pour choisir un jour.

- **EXPORTATIONS RUSSES PAR PÉTROLIER** : les tonnes chargées sur des pétroliers dans les ports russes pendant les 28 derniers jours connus de PortWatch, comparées aux mêmes jours un an plus tôt, port par port. Le graphique **RUSSIE · EXPORTATIONS PAR PÉTROLIER** les donne jour par jour en milliers de tonnes, empilées par mer : Baltique (Primorsk, Ust-Luga…), mer Noire et d'Azov (Novorossiysk, Tuapse…), Arctique, Pacifique et Caspienne. Le FMI estime chaque chargement d'après le tirant d'eau du navire avant et après son escale. Le chiffre réunit pétrole brut, produits raffinés, gaz liquéfié et produits chimiques. C'est un plancher, pas tout le commerce : les pétroliers qui coupent leur AIS ou falsifient leur position (la flotte fantôme) échappent au comptage, et certains terminaux ne sont pas des ports PortWatch (le terminal du CPC près de Novorossiysk, qui charge surtout du brut kazakh ; Kozmino est compté avec Nakhodka). Lisez sa tendance et ses ruptures plutôt que son niveau.

Un navire n'est compté de nouveau au même détroit qu'après 48 heures.

### La carte de chaleur

**Où sont allés les navires (carte de chaleur)** pose sur le globe les endroits où les cargos et les pétroliers ont passé leurs heures pendant le mois du jour affiché, d'après la présence AIS des navires de [Global Fishing Watch](https://globalfishingwatch.org) (récepteurs satellites et côtiers, publiée jusqu'à il y a quatre jours). Elle demande un jeton gratuit : créez-le sur [globalfishingwatch.org/our-apis/tokens](https://globalfishingwatch.org/our-apis/tokens) et collez-le dans Sources › Sources de données, sur la ligne Global Fishing Watch. Global Fishing Watch n'autorise que l'usage non commercial. Pendant le rejeu, la carte de chaleur change une fois que le mois est resté à l'écran une demi-seconde.

Aucune des deux sources ne garde les positions passées de chaque navire : Historique montre le trafic, pas la route d'un navire.
