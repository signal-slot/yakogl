precision mediump float;
varying vec2 v_a[1];
varying vec2 v_b;
varying vec3 v_c[2];
void main() {
    gl_FragColor = vec4(v_a[0] * v_b, v_c[0].xy) + vec4(v_c[1], v_c[0].z);
}
