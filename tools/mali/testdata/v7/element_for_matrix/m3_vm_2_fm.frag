precision mediump float;
uniform mediump mat3 u[2];
uniform mediump mat3 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(w.xyz*u[1],1.0);
    gl_FragColor = r;
}
