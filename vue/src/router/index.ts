import { createRouter, createWebHistory } from "vue-router";
import { useAuthStore } from "@/stores/auth";

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    { path: "/", name: "analysis", component: () => import("@/views/AnalysisView.vue") },
    { path: "/logs", name: "logs", component: () => import("@/views/LogsView.vue") },
    { path: "/agent", name: "agent", component: () => import("@/views/AgentView.vue") },
    { path: "/settings", name: "settings", component: () => import("@/views/SettingsView.vue") },
    { path: "/login", name: "login", component: () => import("@/views/LoginView.vue") },
  ],
});

// 未登录跳 /login；已登录访问 /login 跳工作台
router.beforeEach(async (to) => {
  const auth = useAuthStore();
  const loggedIn = await auth.ensureSession();
  if (to.path === "/login") return loggedIn ? { path: "/" } : true;
  return loggedIn ? true : { path: "/login" };
});

export default router;
