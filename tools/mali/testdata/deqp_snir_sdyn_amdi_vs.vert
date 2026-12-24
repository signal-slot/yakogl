attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform int ui_zero;
uniform int ui_one;
uniform int ui_two;

struct S {
    mediump float    a;
    mediump float    b[3];
    int                c;
};
uniform S s;

void main (void)
{
    v_color = vec4(s.b[ui_one], s.b[ui_zero], s.b[ui_two], s.c);
    gl_Position = a_position;
}
