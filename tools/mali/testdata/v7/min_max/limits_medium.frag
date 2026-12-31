precision mediump float;
varying mediump vec4 v_v;
uniform mediump vec4 u;
void main() {
    gl_FragColor = min(max(v_v * u.x, 0.0), 2.0);
}
