precision mediump float;
varying vec3 v_normal;
uniform vec3 u_sky;
uniform vec3 u_ground;
void main() {
    vec3 n = normalize(v_normal);
    gl_FragColor = vec4(mix(u_ground, u_sky, n.y * 0.5 + 0.5), 1.0);
}
