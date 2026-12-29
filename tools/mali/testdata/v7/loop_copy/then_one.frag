precision highp float;
varying highp vec4 v_h;
void main() {
    float g = 0.25;
    for (int i = 0; i < 1; i++) {
        if (v_h.x > 0.5) {
            for (int j = 0; j < 40; j++) { g = g * v_h.y; }
        } else {
            g = g + v_h.z;
        }
    }
    gl_FragColor = vec4(g);
}
