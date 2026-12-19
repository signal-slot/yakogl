attribute highp vec4 a_position;
varying mediump vec4 v_color;
void main (void) {
    gl_Position = a_position;
    v_color = a_position;
}
