# Plug-in Deepwater pour Claude

Ce dossier contient le plug-in « deepwater » : il laisse Claude (Claude Code, Claude Desktop) lire les données de
Deepwater, en lecture seule. Il apporte :

- le serveur MCP `deepwater` (`.mcp.json`), lancé par `scripts/deepwater-mcp.cmd`, qui retrouve seul où Deepwater est
  installé (`%ProgramFiles%\Deepwater`, où l'installe son installateur, sinon `%LOCALAPPDATA%\Deepwater` ou
  `%LOCALAPPDATA%\Programs\Deepwater` pour une installation réservée à un utilisateur) ; pour une copie dézippée ailleurs,
  la variable d'environnement `DEEPWATER_EXE` donne le chemin complet de son `Deepwater.exe` ;
- un mode d'emploi pour Claude (`skills/deepwater/SKILL.md`).

Il faut que Deepwater soit installé et **ouvert**, avec **IA › LLM › INTÉGRATION › Deepwater dans Claude** activé.
Le plug-in est pour Windows ; sur Mac, utilisez les boutons **AJOUTER** de ce même panneau.

## Installer dans Claude Code

```
claude plugin marketplace add <ce dossier>
claude plugin install deepwater@deepwater-local
```

## Installer dans Claude Desktop

Ajoutez le fichier `deepwater.plugin` depuis la page **Plug-ins** de Claude Desktop. Ce fichier est un zip de
`plugin/deepwater` (la fiche `.claude-plugin/plugin.json` à sa racine).

## Vérifier

```
claude plugin validate plugin/deepwater
claude plugin validate plugin
```
