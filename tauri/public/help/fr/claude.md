# Claude

Deepwater peut laisser votre propre Claude (Claude Code ou Claude Desktop) lire ce que montrent ses pages : vous pouvez donc interroger Claude sur les marchés, le calendrier ou les banques centrales pendant que Deepwater est ouvert. C'est en lecture seule : Claude peut regarder, jamais agir. Ce chapitre n'est pas un onglet de l'en-tête : on y arrive par le **?**. Claude Code utilisé comme modèle dans les environnements de l'onglet IA est décrit au chapitre **IA**.

## L'activer

### Dans l'onglet IA

Ouvrez **IA**, puis **LLM**, puis **INTÉGRATION**. Le panneau **Deepwater dans Claude** est à droite. **ACTIVER** laisse Claude lire les données de Deepwater ; c'est désactivé tant que vous ne l'activez pas, et la ligne à côté indique ensuite combien d'appels Claude a faits depuis le lancement. En dessous, **CLAUDE CODE** et **CLAUDE DESKTOP** indiquent chacun si Deepwater est **ajouté**, **non ajouté**, ou le programme **non installé**, avec un bouton **AJOUTER** ou **RETIRER**. Une note sous les boutons dit quoi faire ensuite.

Pour Claude Desktop, Deepwater ajoute son entrée dans chaque exemplaire du fichier de configuration de Claude qu'il trouve sur l'ordinateur, et en garde d'abord une copie à côté, sous le même nom terminé par `.deepwater-backup`. Si l'un d'eux ne peut pas être lu, aucun n'est modifié, et un message dit lequel. Vos autres serveurs et réglages restent comme ils sont. Quittez ensuite complètement Claude Desktop et rouvrez-le ; Deepwater ne peut pas savoir de l'extérieur lequel de ces fichiers une version donnée de Claude Desktop lit, donc si Deepwater n'y figure pas, utilisez le plug-in ci-dessous.

### Deepwater doit être ouvert

Claude garde les outils de Deepwater même quand Deepwater est fermé : il n'y a rien à reconnecter ni à redémarrer. Pour lire des données, en revanche, Claude passe par le programme ouvert : quand Deepwater est fermé, ou désactivé ici, Claude reçoit un message qui le dit et vous demande de l'ouvrir. Deepwater ne se lance jamais tout seul parce que Claude l'a demandé.

### Le plug-in

Le dépôt du projet contient aussi un plug-in Claude tout prêt, dans le dossier `plugin`. Il retrouve seul le Deepwater installé et donne à Claude un court mode d'emploi des outils. C'est une autre porte d'entrée, pour Claude Code et pour la page **Plug-ins** de Claude Desktop, et il n'a pas besoin des boutons. Il faut tout de même que Deepwater soit activé ci-dessus.

## Ce que Claude peut lire

### Les outils

Claude dispose de 26 outils de lecture : cotations, historique des prix, calendrier économique, actualités, fil en direct (Squawk), données macro, chaînes et faits macro, banques centrales, COT, sentiment des particuliers, indice de risque, prévisions et recherche des banques, horaires des marchés, lectures techniques, zones de liquidité, saisonnalité, scores fondamentaux, le contrôle des données (chiffres clés face à une seconde source), votre journal de trading (track record), et les données enregistrées de l'onglet Data : couverture technique, données techniques, footprint, carnet d'ordres et intérêt ouvert. Ce sont les outils **Lire les données de Deepwater** ; jamais les pages Sources et IA.

## Ce qu'il ne fait jamais

### Garde-fous

- **Aucun ordre, jamais.** Chaque outil ne fait que lire, et aucun ne peut passer, modifier ou annuler une opération.
- **Aucune clé ni mot de passe.** Vos clés d'API et la session Myfxbook ne sortent jamais de Deepwater.
- **Seulement cet ordinateur.** La connexion reste sur `127.0.0.1`, avec une nouvelle clé secrète à chaque lancement. Une page web, ou un programme qui n'a pas la clé, est refusé.
- **Au plus 30 appels par minute**, et un journal des appels : l'outil, ses arguments, s'il a marché et la taille de la réponse, jamais les données. Il est dans le dossier `mcp` de vos données.
- **Le texte des tiers est marqué comme donnée.** Les titres d'actualité et autres arrivent à Claude dans un bloc marqué, avec un rappel qu'ils ne sont pas des instructions.

### Ce qui sort de votre ordinateur

Ce que Claude lit est envoyé à Anthropic, dans votre conversation avec Claude. Désactivez-le quand vous ne le voulez pas.
