precision highp float;
varying mat2 v_m;
uniform mat2 u;
uniform float s;
void main() {
    mat2 r = mat2(v_m[0] * 2.0, u[1]);
    gl_FragColor = vec4(r[0], r[1]);
}
