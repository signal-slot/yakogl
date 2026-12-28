precision mediump float;
varying vec3 v_p;
varying vec3 v_n;
varying vec2 v_uv;
uniform mat4 lvp;
uniform sampler2D sm;
uniform vec2 texel;
float covered(vec4 p) {
    vec3 c = p.xyz / p.w;
    c = c * 0.5 + 0.5;
    float hidden = 0.0;
    for (int k = 0; k < 4; k++) {
        vec2 o = vec2(k == 0 || k == 3 ? -0.5 : 0.5, k < 2 ? -0.5 : 0.5);
        hidden += step(texture2D(sm, c.xy + o * texel).r, c.z - 0.001);
    }
    return c.z < 1.0 ? hidden * 0.25 : 0.0;
}
void main() {
    float light = 1.0 - covered(lvp * vec4(v_p, 1.0));
    gl_FragColor = vec4(light, light, light, 1.0);
}
