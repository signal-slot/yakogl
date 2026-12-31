precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    vec3 r = max(vec3(0.0), max(w.x, 0.5));
    gl_FragColor = u * vec4(r, 1.0);
}
