varying mediump vec4 v_coords;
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
    gl_FragColor = vec4(s.b[ui_one], s.b[ui_zero], s.b[ui_two], s.c);
    
}
