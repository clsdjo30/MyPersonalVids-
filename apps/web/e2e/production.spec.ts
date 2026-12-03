import { expect, test } from "@playwright/test";
import path from "node:path";
import { api, login, uniq } from "./helpers";

const fixture = (f: string) => path.join(import.meta.dirname, "fixtures", f);

test("projet, médias, voix off, publicité complète, validation et export", async ({ page }) => {
  await login(page);
  // 1. Projet créé depuis l'interface.
  const name = uniq("Lancement sérum");
  await page.goto("/projets");
  await page.getByRole("button", { name: "Nouveau projet" }).click();
  await page.getByLabel("Nom *").fill(name);
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await expect(page.getByRole("link", { name })).toBeVisible();

  // 2. Téléversement dans la bibliothèque (contrôle du type réel côté serveur).
  await page.goto("/medias");
  await page.getByLabel("Choisir des fichiers").setInputFiles([fixture("portrait.png"), fixture("product.png")]);
  await expect(page.getByText("2 fichiers téléversés")).toBeVisible();
  await expect(page.getByRole("button", { name: /portrait\.png/ })).toBeVisible();

  // 3. Voix off unitaire : estimation, lancement, suivi et écoute.
  await page.goto("/creation");
  await page.getByRole("tab", { name: "Voix off" }).click();
  await page.getByLabel("Texte").fill("Bonjour, découvrez notre nouveau sérum hydratant.");
  await expect(page.getByTestId("spend-preview")).toContainText("Coût estimé");
  await page.getByTestId("launch").click();
  const tts = page.getByTestId("job-card").first();
  await expect(tts).toHaveAttribute("data-status", "succeeded", { timeout: 60_000 });
  await expect(tts.locator("audio")).toHaveCount(1);

  // 4. Publicité complète (script → voix → avatar → montage → export) avec fournisseurs simulés.
  await page.getByRole("tab", { name: "Publicité complète" }).click();
  await page.getByLabel("Projet *").selectOption({ label: name });
  await page.getByLabel("Produit", { exact: true }).fill("Sérum Éclat");
  await page.getByLabel("Cible").fill("Femmes 25-40 ans, peau sèche");
  await page.getByRole("button", { name: "Choisir" }).first().click();
  await page.getByRole("dialog").getByRole("button", { name: /portrait\.png/ }).first().click();
  await expect(page.getByTestId("spend-preview")).toContainText("Coût estimé");
  await page.getByTestId("launch").click();
  const ad = page.getByTestId("job-card").first();
  await expect(ad).toHaveAttribute("data-status", "succeeded", { timeout: 110_000 });

  // 5. Le rendu apparaît dans le studio de montage, est validé puis publié (export manuel).
  await page.goto("/montage");
  await page.getByRole("tab", { name: "Rendus" }).click();
  await expect(page.locator("video").first()).toBeVisible();
  await page.getByRole("button", { name: "Valider" }).first().click();
  await expect(page.getByText("Validé").first()).toBeVisible();
  await page.getByRole("link", { name: "Publier →" }).first().click();
  await expect(page.getByRole("dialog", { name: "Nouvelle publication" })).toBeVisible();
  await page.getByLabel("Légende").fill("Notre sérum Éclat est arrivé ✨");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await page.getByRole("button", { name: "Valider" }).first().click();
  const approve = page.getByRole("dialog", { name: "Valider" });
  await expect(approve.getByRole("button", { name: "Valider" })).toBeDisabled();
  await approve.getByText("J'ai vérifié les droits").click();
  await approve.getByRole("button", { name: "Valider" }).click();
  await expect(page.getByText("Validée")).toBeVisible();
  await page.getByRole("button", { name: "Exporter" }).click();
  const exp = page.getByRole("dialog", { name: "Exporter" });
  await expect(exp.getByText("Contenu créé avec l'aide de l'IA", { exact: false })).toBeHidden(); // la légende est dans un champ
  await expect(exp.getByLabel("Légende")).toHaveValue(/Contenu créé avec l'aide de l'IA/);
  await expect(exp.getByRole("link", { name: /\.mp4/ })).toHaveAttribute("href", /\/api\/v1\/public\/media\/.+sig=/);

  // 6. Les coûts apparaissent dans le tableau de bord financier et le journal.
  await page.goto("/finances");
  await page.getByRole("tab", { name: "Journal des coûts" }).click();
  await expect(page.getByRole("cell", { name: "mock" }).first()).toBeVisible();
});

test("budget mensuel et confirmation de dépense", async ({ page }) => {
  await login(page);
  // Seuil de confirmation très bas : toute génération demande une confirmation explicite.
  const budgets = await api(page, "GET", "/budgets");
  const monthly = budgets.items.find((b: any) => b.scope === "monthly");
  if (monthly) await api(page, "PATCH", `/budgets/${monthly.id}`, { confirm_threshold_micros: 1 });
  else await api(page, "POST", "/budgets", { scope: "monthly", limit_micros: 50_000_000, confirm_threshold_micros: 1 });
  await page.goto("/creation");
  await page.getByRole("tab", { name: "Image" }).click();
  await page.getByLabel("Description (prompt)").fill("Flacon de sérum sur fond pastel, lumière douce");
  await expect(page.getByTestId("spend-preview")).toContainText("Confirmation requise");
  await page.getByTestId("launch").click();
  const card = page.getByTestId("job-card").first();
  await expect(card).toHaveAttribute("data-status", "awaiting_confirmation");
  await card.getByRole("button", { name: "Confirmer la dépense" }).click();
  await expect(card).toHaveAttribute("data-status", "succeeded", { timeout: 60_000 });
  await expect(card.locator("img")).toHaveCount(1);
  // Remise à zéro du seuil pour les autres tests.
  const after = await api(page, "GET", "/budgets");
  await api(page, "PATCH", `/budgets/${after.items.find((b: any) => b.scope === "monthly").id}`, { confirm_threshold_micros: null });
});

test("personnage récurrent : référence et génération cohérente", async ({ page }) => {
  await login(page);
  await page.goto("/personnages");
  await page.getByRole("button", { name: "Nouveau personnage" }).click();
  const actor = uniq("Léa");
  await page.getByLabel("Nom *").fill(actor);
  await page.getByLabel("Description d'identité").fill("Femme 30 ans, cheveux châtains mi-longs, sourire naturel");
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toContainText(actor);
  await page.getByRole("button", { name: "Choisir" }).click();
  await page.getByRole("dialog").getByRole("button", { name: /portrait\.png/ }).first().click();
  await page.getByRole("button", { name: "Ajouter", exact: true }).click();
  await expect(page.getByText("Référence ajoutée")).toBeVisible();
  await page.getByRole("tab", { name: "Générer une référence" }).click();
  await page.getByTestId("launch").click();
  await expect(page.getByTestId("job-card").first()).toHaveAttribute("data-status", "succeeded", { timeout: 60_000 });
  await page.getByRole("tab", { name: "Références" }).click();
  // Référence téléversée + image générée, ajoutée automatiquement aux références.
  await expect(page.getByTestId("actor-ref")).toHaveCount(2);
  await expect(page.getByTestId("actor-ref").first().locator("img")).toBeVisible();
});

test("montage manuel : timeline, texte, sous-titres et rendu", async ({ page }) => {
  await login(page);
  const projects = await api(page, "GET", "/projects");
  const project = projects.items[0] ?? (await api(page, "POST", "/projects", { name: uniq("Montage") }));
  await page.goto(`/montage?projet=${project.id}`);
  await page.getByRole("button", { name: "Nouveau montage" }).click();
  const dlg = page.getByRole("dialog", { name: "Nouveau montage" });
  await dlg.getByLabel("Nom *").fill(uniq("Teaser"));
  await dlg.getByLabel("Projet *").selectOption(project.id);
  await dlg.getByRole("button", { name: "Choisir" }).click();
  await page.getByRole("dialog").last().getByRole("button", { name: /product\.png/ }).first().click();
  await dlg.getByRole("button", { name: "Créer" }).click();
  await expect(page.getByRole("listbox", { name: "Timeline" })).toBeVisible();
  await page.getByRole("tab", { name: "Textes" }).click();
  await page.getByRole("button", { name: "Ajouter un texte" }).click();
  await page.getByRole("tab", { name: "Sous-titres" }).click();
  await page.getByLabel("Texte à répartir").fill("Le sérum qui change tout pour votre peau");
  await page.getByRole("button", { name: "Répartir automatiquement" }).click();
  await page.getByRole("button", { name: "Enregistrer" }).click();
  await expect(page.getByRole("button", { name: "Enregistré" })).toBeDisabled();
  await page.getByRole("tab", { name: "Rendu" }).click();
  await page.getByTestId("launch").click();
  await expect(page.getByTestId("job-card").first()).toHaveAttribute("data-status", "succeeded", { timeout: 90_000 });
  await expect(page.locator("video").first()).toBeVisible();
});
