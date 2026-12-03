// Internationalisation : le français est la langue de référence ; toute chaîne visible passe
// par `t()` (un test vérifie que chaque clé utilisée existe dans le dictionnaire).
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import fr from "./fr";

void i18n.use(initReactI18next).init({
  resources: { fr: { translation: fr } },
  lng: "fr",
  fallbackLng: "fr",
  interpolation: { escapeValue: false },
  returnNull: false,
});

export default i18n;
