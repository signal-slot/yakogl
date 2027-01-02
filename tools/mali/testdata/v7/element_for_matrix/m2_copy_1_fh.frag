precision highp float;
uniform highp mat2 u[1];
uniform highp mat2 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    mat2 l = u[0]; r = vec4(l*w.xy,0.0,1.0);
    gl_FragColor = r;
}
