precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform sampler2D u_lut;
const float SIZE = 16.0;
vec3 slice(vec3 c, float z) {
    vec2 uv = vec2((c.x * (SIZE - 1.0) + 0.5 + z * SIZE) / (SIZE * SIZE), (c.y * (SIZE - 1.0) + 0.5) / SIZE);
    return texture2D(u_lut, uv).rgb;
}
void main() {
    vec4 t = texture2D(u_tex, v_uv);
    vec3 c = clamp(t.rgb, 0.0, 1.0);
    float b = c.z * (SIZE - 1.0);
    float lo = floor(b);
    gl_FragColor = vec4(mix(slice(c, lo), slice(c, min(lo + 1.0, SIZE - 1.0)), b - lo), t.a);
}
