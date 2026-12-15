<script setup lang="ts">
import { ConfigProvider } from "antdv-next";
import zhCN from "antdv-next/locale/zh_CN";
import { Activity, CircleUserRound, LogOut } from "@lucide/vue";
import { computed, onMounted, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useAuthStore } from "@/stores/auth";
import "antdv-next/dist/reset.css";
import "./styles.css";

const route = useRoute();
const router = useRouter();
const auth = useAuthStore();
const user = computed(() => auth.username);

onMounted(() => {
  void auth.ensureSession();
});
watch(
  () => route.path,
  () => {
    void auth.ensureSession();
  },
);

async function logout() {
  await auth.logout();
  await router.push("/login");
}
</script>

<template>
  <ConfigProvider
    :locale="zhCN"
    :theme="{
      token: {
        colorPrimary: '#105cc7',
        borderRadius: 7,
        fontFamily: 'Segoe UI, Microsoft YaHei, sans-serif',
      },
    }"
  >
    <header class="topbar">
      <div class="topbar-inner">
        <RouterLink to="/" class="brand" aria-label="OpenTelemetry 首页">
          <span class="brand-mark"><Activity :size="19" :stroke-width="2.5" /></span>
          <span>OpenTelemetry</span>
        </RouterLink>
        <nav aria-label="主导航" class="navigation">
          <RouterLink to="/">追踪分析</RouterLink>
          <RouterLink to="/logs">日志查看</RouterLink>
          <RouterLink to="/agent">分析智能体</RouterLink>
          <RouterLink to="/settings">模型设置</RouterLink>
        </nav>
        <div class="account">
          <span class="demo"><i />实时数据</span>
          <button
            v-if="user"
            class="account-action"
            type="button"
            aria-label="退出登录"
            @click="logout"
          >
            <LogOut :size="16" />{{ user }}
          </button>
          <RouterLink v-else class="account-action" to="/login"
            ><CircleUserRound :size="17" />登录</RouterLink
          >
        </div>
      </div>
    </header>
    <RouterView />
  </ConfigProvider>
</template>

<style scoped>
.topbar {
  container-type: inline-size;
  height: var(--topbar-height);
  color: #f4f8ff;
  background: var(--navy);
  border-bottom: 1px solid #243c59;
}
.topbar-inner {
  height: 100%;
  padding: 0 var(--page-gutter);
  display: flex;
  align-items: center;
  gap: 36px;
}
.brand {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  color: inherit;
  text-decoration: none;
  font-size: 17px;
  font-weight: 700;
  letter-spacing: -0.3px;
}
.brand-mark {
  display: grid;
  place-items: center;
  width: 33px;
  height: 33px;
  border-radius: 8px;
  background: #d4e8ff;
  color: #144e9c;
}
.navigation {
  height: 100%;
  display: flex;
}
.navigation a {
  display: grid;
  place-items: center;
  padding: 0 4px;
  border-bottom: 2px solid transparent;
  text-decoration: none;
  color: #b6c8dd;
  font-size: 13px;
}
.navigation .router-link-exact-active {
  color: #fff;
  border-color: #79b8ff;
}
.account {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 20px;
  font-size: 13px;
  white-space: nowrap;
}
.demo,
.account-action {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}
.demo {
  color: #c2d7ed;
}
.demo i {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #70cdbb;
}
.account-action {
  background: none;
  border: 0;
  border-left: 1px solid #3c536e;
  color: inherit;
  text-decoration: none;
  padding: 2px 0 2px 17px;
}
@container (max-width: 600px) {
  .topbar-inner {
    padding: 0 15px;
    gap: 14px;
  }
  .navigation {
    display: none;
  }
  .account {
    gap: 12px;
  }
  .account-action {
    padding-left: 10px;
  }
}
</style>
