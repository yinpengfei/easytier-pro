<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { Button, InputNumber, InputText, Textarea, ToggleSwitch, useToast } from 'primevue';
import ApiClient, { ProNetworkTemplate } from '../modules/api';

const props = defineProps<{
    api?: ApiClient;
}>();

const toast = useToast();
const loading = ref(false);
const saving = ref(false);

const form = ref<ProNetworkTemplate>({
    network_name: '',
    network_secret: '',
    network_length: 16,
    peer_urls: [],
    listener_urls: ['tcp://0.0.0.0:11010', 'udp://0.0.0.0:11010'],
    disable_relay_data: true,
    latency_first: false,
    enable_kcp_proxy: false,
    multi_thread: true,
    bind_device: true,
});

const peerUrlsText = ref('');
const listenerUrlsText = ref('');

const loadTemplate = async () => {
    if (!props.api) return;
    loading.value = true;
    try {
        const tpl = await props.api.get_pro_template();
        if (!tpl) return;
        form.value = tpl;
        peerUrlsText.value = (tpl.peer_urls || []).join('\n');
        listenerUrlsText.value = (tpl.listener_urls || []).join('\n');
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '加载模板失败', detail: String(e), life: 3000 });
    } finally {
        loading.value = false;
    }
};

onMounted(loadTemplate);

const saveTemplate = async () => {
    if (!props.api) return;
    saving.value = true;
    try {
        const payload: ProNetworkTemplate = {
            ...form.value,
            peer_urls: peerUrlsText.value.split('\n').map((s) => s.trim()).filter(Boolean),
            listener_urls: listenerUrlsText.value.split('\n').map((s) => s.trim()).filter(Boolean),
        };
        await props.api.update_pro_template(payload);
        toast.add({ severity: 'success', summary: '网络模板已保存', life: 2500 });
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '保存失败', detail: String(e?.response?.data || e), life: 3000 });
    } finally {
        saving.value = false;
    }
};
</script>

<template>
    <div class="max-w-3xl space-y-4">
        <div>
            <h2 class="text-2xl font-bold text-gray-800 dark:text-gray-100">网络模板 (Network Template)</h2>
            <p class="text-sm text-gray-500">
                配置全局默认组网参数，新节点在「设备总览」中点击「入网」即可一键套用并分配静态虚拟 IP
            </p>
        </div>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div>
                <label class="block text-sm font-medium mb-1">网络名称 (network_name)</label>
                <InputText v-model="form.network_name" class="w-full" />
            </div>
            <div>
                <label class="block text-sm font-medium mb-1">网络密钥 (network_secret)</label>
                <InputText v-model="form.network_secret" class="w-full" type="password" />
            </div>
            <div>
                <label class="block text-sm font-medium mb-1">IPv4 网络前缀长度</label>
                <InputNumber v-model="form.network_length" :min="0" :max="32" :allowEmpty="false" class="w-full" />
            </div>
        </div>

        <div>
            <label class="block text-sm font-medium mb-1">默认 Peers 地址 (每行一个，支持 wss://.../tunnel)</label>
            <Textarea v-model="peerUrlsText" rows="3" class="w-full font-mono text-sm" />
        </div>

        <div>
            <label class="block text-sm font-medium mb-1">默认监听地址 (每行一个)</label>
            <Textarea v-model="listenerUrlsText" rows="3" class="w-full font-mono text-sm" />
        </div>

        <div class="flex flex-wrap gap-6 pt-2">
            <div class="flex items-center gap-2">
                <ToggleSwitch v-model="form.disable_relay_data" inputId="tplNoRelay" />
                <label for="tplNoRelay" class="text-sm">默认禁止中继业务流量 (防蹭带宽)</label>
            </div>
            <div class="flex items-center gap-2">
                <ToggleSwitch v-model="form.latency_first" inputId="tplLatency" />
                <label for="tplLatency" class="text-sm">默认延迟优先</label>
            </div>
            <div class="flex items-center gap-2">
                <ToggleSwitch v-model="form.enable_kcp_proxy" inputId="tplKcp" />
                <label for="tplKcp" class="text-sm">默认启用 KCP 代理</label>
            </div>
        </div>

        <div class="pt-2">
            <Button label="保存网络模板" icon="pi pi-save" :loading="saving" @click="saveTemplate" />
        </div>
    </div>
</template>
