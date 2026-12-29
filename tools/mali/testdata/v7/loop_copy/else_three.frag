precision highp float;
varying highp vec4 v_h;
void main() {
    float g = 0.25;
    for (int i = 0; i < 3; i++) {
        if (v_h.x > 0.5) {
            g = g + v_h.z;
        } else {
            for (int j = 0; j < 40; j++) { g = g * v_h.y; }
        }
        g = g + 1.0;
    }
    gl_FragColor = vec4(g);
}
