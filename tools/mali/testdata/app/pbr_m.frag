precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform vec3 eye;
uniform vec3 at[4];
uniform vec3 power[4];
uniform vec3 base;
uniform float metal, rough;

/* the GGX lobe over pi, and Smith's masking of it for both directions */
float lobe(float nh, float a2) {
    float d = 1.0 - nh * nh * (1.0 - a2);
    return a2 / (3.14159265 * d * d);
}

float masking(float nl, float nv, float a2) {
    float l = nv * sqrt(nl * nl * (1.0 - a2) + a2);
    float v = nl * sqrt(nv * nv * (1.0 - a2) + a2);
    return 0.5 / max(l + v, 1e-4);
}

vec3 mirror(vec3 head_on, float vh) {
    return mix(head_on, vec3(1.0), pow(1.0 - vh, 5.0));
}

void main() {
    vec3 n = normalize(v_n);
    vec3 v = normalize(eye - v_p);
    float nv = clamp(dot(n, v), 0.0, 1.0);
    float a2 = pow(max(rough, 0.05), 4.0);
    vec3 head_on = mix(vec3(0.05), base, metal);
    vec3 sum = base * 0.02;
    for (int i = 0; i < 4; ++i) {
        vec3 to = at[i] - v_p;
        vec3 l = normalize(to);
        vec3 h = normalize(l + v);
        float nl = clamp(dot(n, l), 0.0, 1.0);
        vec3 f = mirror(head_on, clamp(dot(v, h), 0.0, 1.0));
        vec3 spread = (1.0 - f) * (1.0 - metal) * base / 3.14159265;
        float shine = lobe(clamp(dot(n, h), 0.0, 1.0), a2) * masking(nl, nv, a2);
        sum += (spread + f * shine) * power[i] * nl / dot(to, to);
    }
    gl_FragColor = vec4(pow(sum / (1.0 + sum), vec3(1.0 / 2.2)), 1.0);
}
