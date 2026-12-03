import { expect, test } from "@playwright/test";
import { login } from "./helpers";

test("navigation mobile par tiroir", async ({ page }) => {
  await login(page);
  await page.goto("/");
  await expect(page.getByRole("navigation", { name: "Navigation principale" })).toBeHidden();
  await page.getByRole("button", { name: "Ouvrir le menu" }).click();
  await page.getByRole("dialog", { name: "Navigation principale" }).getByRole("link", { name: "Bibliothèque multimédia" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Bibliothèque multimédia");
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
  expect(overflow).toBeFalsy();
});
