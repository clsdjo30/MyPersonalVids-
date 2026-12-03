import { expect, test } from "@playwright/test";
import { login } from "./helpers";

const SCREENS: [string, RegExp][] = [
  ["/", /Tableau de bord/], ["/projets", /Gestion des projets/], ["/personnages", /Bibliothèque de personnages/], ["/voix", /Bibliothèque de voix/],
  ["/creation", /Studio de création/], ["/montage", /Studio de montage/], ["/medias", /Bibliothèque multimédia/], ["/campagnes", /Campagnes/],
  ["/calendrier", /Calendrier éditorial/], ["/generations", /Gestionnaire des générations/], ["/modeles", /Catalogue des modèles IA/],
  ["/comparateur", /Comparateur de modèles/], ["/finances", /Tableau de bord financier/], ["/parametres", /Paramètres et intégrations/], ["/administration", /Administration/],
];

test("redirige vers la connexion sans session puis se connecte", async ({ page }) => {
  await page.goto("/finances");
  await expect(page).toHaveURL(/\/connexion\?retour=%2Ffinances/);
  await expect(page.getByText("L'inscription publique est désactivée", { exact: false })).toBeVisible();
  await page.getByTestId("dev-login").click();
  await expect(page.getByRole("heading", { level: 1, name: "Tableau de bord financier" })).toBeVisible();
});

test("les 15 écrans s'affichent sans erreur", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && !m.text().includes("401") && errors.push(m.text()));
  await login(page);
  for (const [path, title] of SCREENS) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 }), path).toHaveText(title);
    await expect(page.getByRole("alert").filter({ hasText: "Une erreur est survenue" })).toHaveCount(0);
  }
  expect(errors).toEqual([]);
});

test("le flux temps réel est connecté", async ({ page }) => {
  await login(page);
  await page.goto("/");
  await expect(page.getByText("Temps réel actif")).toBeVisible();
});

test("un lecteur ne peut pas lancer de génération", async ({ page }) => {
  await login(page, "viewer");
  await page.goto("/creation");
  await page.getByRole("tab", { name: "Voix off" }).click();
  await expect(page.getByText("Lecture seule", { exact: false }).first()).toBeVisible();
  await expect(page.getByTestId("launch")).toBeDisabled();
  await page.goto("/administration");
  await expect(page.getByRole("link", { name: "Administration" })).toHaveCount(0);
});
