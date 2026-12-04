# Géo

L'onglet Géo place les matières premières sur une carte : d'où viennent celles du monde, ce qu'elles valent en ce moment, et les routes maritimes qui les transportent. Une barre latérale à gauche réunit les couches ; le globe occupe le reste de la page. Dans une fenêtre étroite tenue en hauteur, le globe passe en haut et la barre latérale dessous.

## Le globe

Faites glisser le globe pour le tourner, utilisez la molette (ou **+** et **−**) pour zoomer, et cliquez sur un point ou un losange pour en voir le détail dans la barre latérale. **▶** fait tourner le globe lentement et met en mouvement les tirets des routes maritimes ; appuyez de nouveau pour l'arrêter. **⟲** ramène la vue de départ, centrée sur l'Atlantique. Le globe ne bouge que tant que la page est à l'écran.

## Matières premières

Le panneau **MATIÈRES PREMIÈRES** liste les seize matières premières qui ont un prix en direct dans Marché › Markets Watch, en cinq groupes : énergie, métaux précieux, métaux industriels, céréales et bétail, matières tropicales. Chaque ligne donne le nombre de sites dessinés, le prix de son contrat à terme le plus proche (Yahoo Finance, la même cotation que Markets Watch) et sa variation du jour. Le pétrole brut affiche le Brent ; les produits raffinés, l'essence RBOB ; le détail d'un site montre tous les prix liés à sa matière (Brent et WTI, essence et fioul domestique).

Cliquez sur une ligne pour afficher ou masquer les sites de cette matière ; **TOUS** et **AUCUN** les basculent tous à la fois. Cliquez sur le nom d'un groupe (ÉNERGIE, MÉTAUX PRÉCIEUX…) pour masquer ou afficher tous les sites de ce groupe : sa case est pleine quand tous sont affichés, à moitié quand seuls certains le sont, avec leur nombre. Le ▾ au bout du nom d'un groupe replie ses lignes, pour raccourcir la liste ; ▸ les déplie. Ces deux choix sont conservés. Les points prennent la couleur de leur groupe.

Les sites sont les plus grands gisements de pétrole et de gaz, raffineries, mines et régions de culture de chaque matière. Chacun a une courte note et un lien vers la source qui a servi à le vérifier ; la liste et ses sources sont dans le fichier `geo/SOURCES.txt` de l'application. Deepwater n'affiche aucun chiffre de production que sa source ne donne pas.

## Transport maritime

Le panneau **TRANSPORT MARITIME** a quatre couches :

- **Routes des porte-conteneurs** (bleu) et **Routes des pétroliers** (rouge) : les grandes routes des porte-conteneurs et des pétroliers de brut, comme Asie – Europe par Malacca et Suez ou par le cap de Bonne-Espérance, le transpacifique, le golfe Persique vers l'Asie de l'Est, l'Afrique de l'Ouest vers l'Europe et l'Asie. Deepwater les trace à partir de leurs points de passage habituels. Elles montrent où va le commerce, pas combien de navires y naviguent.
- **Détroits stratégiques** (losanges) : les détroits et canaux par lesquels le commerce doit passer, comme Ormuz, Malacca, Suez, Bab el-Mandeb, Panama, les détroits turcs et le cap de Bonne-Espérance. Cliquez sur l'un d'eux, sur le globe ou dans la liste sous l'interrupteur, pour y tourner le globe et lire ses chiffres de flux pétrolier et de trafic (de l'EIA et des autorités des canaux, avec leur année) et les routes tracées à travers lui.
- **Navires en direct (AIS)** : les positions que diffusent les grands navires marchands, via AISStream.io.

### Navires en direct

Les navires en direct demandent une clé gratuite d'[aisstream.io](https://aisstream.io) (on s'y connecte avec un compte GitHub). Collez-la dans Sources › Sources de données, sur la ligne AISStream.io. Sans clé, le panneau le dit et donne un lien vers les deux endroits.

Avec une clé, Deepwater ouvre le flux tant que la page Géo est à l'écran et le ferme une minute après que vous l'avez quittée. Les navires apparaissent au fil de leurs messages : un navire en route envoie sa position toutes les quelques secondes, mais son type et sa taille seulement toutes les six minutes, et il n'est dessiné qu'une fois les deux connus. La carte se remplit donc pendant les premières minutes. Ce qui a été reçu reste en mémoire jusqu'à la fermeture de Deepwater : la visite suivante reprend là où vous l'avez laissée.

- **CARGOS** correspond aux types AIS 70 à 79, **PÉTROLIERS** aux types 80 à 89. L'AIS ne distingue pas un porte-conteneurs d'un vraquier : les deux sont des cargos. Les nombres à côté des boutons comptent les navires de chaque sorte entendus dans les trois dernières heures.
- **TOUTE LONGUEUR**, **≥ 200 M**, **≥ 300 M** écartent les plus petits navires. Les très grands pétroliers (VLCC) et les plus gros porte-conteneurs dépassent 300 m.
- La ligne sous les boutons compte les navires affichés, les navires entendus et ceux dont le type est connu.

AISStream relaie des récepteurs côtiers : un navire au large garde sa dernière position jusqu'à ce qu'il revienne à portée ; les positions de plus de trois heures ne sont pas dessinées, et un point pâli a plus de 30 minutes. Cliquez sur un navire pour voir son nom, sa longueur, sa vitesse, son cap, sa destination déclarée et l'âge de son dernier message.
