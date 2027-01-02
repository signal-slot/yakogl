precision highp float;
uniform highp mat3 u[1];
uniform highp vec4 w;
void main() {
    vec4 r = vec4(0.0);
    vec3 v = w.xyz; v *= u[0]; r = vec4(v,1.0);
    gl_FragColor = r;
}
