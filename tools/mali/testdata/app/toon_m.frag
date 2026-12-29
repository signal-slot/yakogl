precision mediump float;
varying vec3 v_world;
varying vec3 v_normal;
varying vec2 v_uv;
uniform vec3 u_lightDir;
uniform vec3 u_eye;
uniform vec3 u_color;
float band(float x) {
    if (x > 0.95) return 1.0;
    if (x > 0.5) return 0.7;
    if (x > 0.25) return 0.4;
    return 0.2;
}
void main() {
    vec3 n = normalize(v_normal);
    vec3 v = normalize(u_eye - v_world);
    float rim = smoothstep(0.6, 0.7, 1.0 - max(dot(n, v), 0.0));
    float spec = step(0.9, max(dot(n, normalize(u_lightDir + v)), 0.0));
    vec3 c = u_color * band(dot(n, u_lightDir)) + spec * 0.5;
    gl_FragColor = vec4(mix(c, vec3(0.0), rim), 1.0);
}
