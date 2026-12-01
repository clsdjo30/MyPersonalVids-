// Constantes métier partagées avec l'API (valeurs techniques ; libellés dans le dictionnaire).
export const KIND_CAPABILITY: Record<string, string> = {
  script_generate: "text_generation", hooks_generate: "text_generation", content_generate: "text_generation",
  translate: "translation", image_generate: "image_generation", actor_image: "image_edit", tts: "text_to_speech",
  voice_clone: "voice_clone", lip_sync: "lip_sync", talking_avatar: "talking_avatar", image_to_video: "image_to_video",
  product_video: "image_to_video", text_to_video: "text_to_video", transcribe: "transcription", upscale: "upscale",
  remove_background: "background_removal", music: "music", sound_effect: "sound_effects", quality_judge: "quality_judge",
};
export const CAPABILITIES = ["text_generation", "quality_judge", "image_generation", "image_edit", "text_to_speech", "voice_clone", "lip_sync", "talking_avatar", "image_to_video", "text_to_video", "transcription", "translation", "upscale", "background_removal", "music", "sound_effects"];
export const JOB_KINDS = [...Object.keys(KIND_CAPABILITY), "render", "pipeline", "benchmark", "publish", "maintenance"];
export const JOB_STATUSES = ["awaiting_confirmation", "queued", "running", "waiting_provider", "succeeded", "failed", "canceled"];
export const TERMINAL = ["succeeded", "failed", "canceled"];
export const MODES = ["economic", "balanced", "quality", "manual"];
export const PLATFORMS = ["tiktok", "instagram_reels", "instagram_feed", "facebook_feed", "facebook_reels", "facebook_stories", "youtube_shorts", "youtube", "generic"];
export const TEMPLATES = ["ugc", "facebook_feed", "tiktok", "instagram_reels", "youtube_shorts", "affiliate", "product_showcase"];
export const ASPECTS: Record<string, [number, number]> = { "9:16": [1080, 1920], "1:1": [1080, 1080], "4:5": [1080, 1350], "16:9": [1920, 1080] };
export const ASSET_KINDS = ["image", "video", "audio", "subtitle", "document", "other"];

export const statusTone = (s: string) =>
  ({ succeeded: "ok", failed: "bad", canceled: "muted", running: "info", waiting_provider: "info", queued: "muted", awaiting_confirmation: "warn" } as Record<string, string>)[s] ?? "muted";
export const maturityTone = (m: string) => ({ validated: "ok", integrated: "info", simulated: "warn", real: "ok" } as Record<string, string>)[m] ?? "muted";
