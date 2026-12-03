# Publication sur les réseaux sociaux

## Règles (ADR-011, CDC01 §2 et §6)

- **Jamais automatique par défaut.** Une publication passe par : brouillon → approbation
  humaine (droits vérifiés, divulgation IA, mention d'affiliation si applicable) →
  programmation éventuelle → envoi.
- **API officielles uniquement.** Pas d'automatisation de navigateur, pas de
  contournement des conditions d'utilisation des plateformes.
- **Repli manuel toujours disponible** : l'export prépare la vidéo finale et la légende
  (avec divulgations) pour une mise en ligne à la main.

## État actuel

| Plateforme | Connecteur | Comportement à l'heure programmée |
|---|---|---|
| TikTok | non configuré | passage en « exporté » : fichier et légende prêts à publier à la main |
| Instagram (Reels) / Facebook | non configuré | idem |
| YouTube (Shorts) | non configuré | idem |
| LinkedIn | non configuré | idem |

Le moteur de publication (`crates/jobs/src/publish.rs`) définit l'interface `Connector`
(publier une vidéo approuvée, renvoyer l'identifiant et l'URL externes) et le cycle complet
(programmation, envoi, statut `published` ou `failed` avec message). Aucun connecteur n'est
livré, car chacun exige un compte développeur, une application validée par la plateforme et
des jetons de l'utilisateur, c'est-à-dire un **accès externe à fournir par l'utilisateur**.

## Ajouter un connecteur (quand les accès existent)

| Plateforme | API officielle | Prérequis côté utilisateur |
|---|---|---|
| YouTube | YouTube Data API v3 (`videos.insert`, OAuth 2.0) | Projet Google Cloud, écran de consentement, quota ; vérification Google pour sortir du mode test |
| TikTok | Content Posting API (Direct Post) | Application TikTok for Developers, audit de l'application pour la publication publique |
| Instagram / Facebook | Graph API (Reels : conteneur média puis publication) | Compte professionnel lié à une Page, application Meta en mode Live, revue des autorisations |
| LinkedIn | Posts API + Videos API | Application LinkedIn, produit « Share on LinkedIn » |

Étapes : implémenter `Connector` pour la plateforme, lire les jetons depuis
l'environnement (jamais en base en clair), l'enregistrer dans `connector()`, ajouter des
tests contre un serveur simulé, puis un test réel unique **après autorisation**.

## Statistiques de performance

Sans connecteur, les métriques (impressions, vues, clics, conversions, dépense publicitaire)
se saisissent par variante dans la fiche de la campagne, en distinguant organique, payant et
qualité intrinsèque ; le rapport A/B calcule CTR, CVR, CPA et coût de production. L'import
automatique suivra les connecteurs. Les API de statistiques (YouTube Analytics,
TikTok Research/Business, Meta Insights) suivront les mêmes conditions d'accès.
