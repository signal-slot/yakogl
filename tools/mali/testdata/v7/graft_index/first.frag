precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
uniform highp vec4 w;
void main() {
    vec3 t = v.xyz - abs(u[i]);
    gl_FragColor = vec4(v.x, distance(w.xyz, t), v.y, 1.0);
}
