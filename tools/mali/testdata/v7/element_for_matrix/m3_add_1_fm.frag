precision mediump float;
uniform mediump mat3 u[1];
uniform mediump mat3 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    mat3 l = u[0]+q; r = vec4(l*w.xyz,1.0);
    gl_FragColor = r;
}
