precision mediump float;
varying vec3 v_normal;
uniform vec3 u_low;
uniform vec3 u_high;
void main() {
    gl_FragColor = vec4(mix(u_low, u_high, normalize(v_normal).y * 0.5 + 0.5), 1.0);
}
