precision mediump float;
varying vec3 v_world;
varying vec3 v_normal;
varying vec2 v_uv;
uniform sampler2D u_splat;
uniform sampler2D u_grass;
uniform sampler2D u_rock;
uniform sampler2D u_sand;
uniform sampler2D u_snow;
uniform vec4 u_tiling;
uniform vec3 u_sun;
vec3 triplanar(sampler2D t, vec3 p, vec3 w) {
    return texture2D(t, p.yz).rgb * w.x + texture2D(t, p.zx).rgb * w.y + texture2D(t, p.xy).rgb * w.z;
}
void main() {
    vec3 n = normalize(v_normal);
    vec3 w = abs(n);
    w /= w.x + w.y + w.z;
    vec4 s = texture2D(u_splat, v_uv);
    s /= dot(s, vec4(1.0));
    vec3 c = texture2D(u_grass, v_world.xz * u_tiling.x).rgb * s.r;
    c += triplanar(u_rock, v_world * u_tiling.y, w) * s.g;
    c += texture2D(u_sand, v_world.xz * u_tiling.z).rgb * s.b;
    c += texture2D(u_snow, v_world.xz * u_tiling.w).rgb * s.a;
    gl_FragColor = vec4(c * (0.3 + 0.7 * max(dot(n, u_sun), 0.0)), 1.0);
}
