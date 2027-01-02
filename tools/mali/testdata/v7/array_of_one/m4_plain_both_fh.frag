precision highp float;
uniform highp mat4 u[1];
uniform highp vec4 w;
void main() {
    vec4 r = vec4(0.0);
    vec4 v = w*2.0; r = vec4(v*u[0] + u[0]*v);
    gl_FragColor = r;
}
