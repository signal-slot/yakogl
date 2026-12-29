precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform vec3 u_sh[9];
uniform sampler2D u_albedo;
vec3 irradiance(vec3 n) {
    vec3 c = u_sh[0];
    c += u_sh[1] * n.y + u_sh[2] * n.z + u_sh[3] * n.x;
    c += u_sh[4] * (n.x * n.y) + u_sh[5] * (n.y * n.z) + u_sh[7] * (n.x * n.z);
    c += u_sh[6] * (3.0 * n.z * n.z - 1.0);
    c += u_sh[8] * (n.x * n.x - n.y * n.y);
    return max(c, vec3(0.0));
}
void main() {
    vec3 base = texture2D(u_albedo, v_uv).rgb;
    gl_FragColor = vec4(base * irradiance(normalize(v_normal)), 1.0);
}
