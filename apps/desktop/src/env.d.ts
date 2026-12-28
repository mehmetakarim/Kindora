/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Supabase proje adresi (derleme zamanında; boşsa bulut hesabı kapalıdır). */
  readonly VITE_SUPABASE_URL?: string;
  /** Yalnız YAYIMLANABİLİR anahtar. Gizli/service_role anahtarı reddedilir. */
  readonly VITE_SUPABASE_PUBLISHABLE_KEY?: string;
}
