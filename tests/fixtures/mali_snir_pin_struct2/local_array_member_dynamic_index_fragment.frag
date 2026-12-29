varying mediump vec4 v_coords;
uniform int ui_zero;
uniform int ui_one;
uniform int ui_two;

struct S {
    mediump float    a;
    mediump float    b[3];
    int                c;
};

void main (void)
{
    S s;
    s.a = v_coords.w;
    s.c = ui_one;
    s.b[0] = v_coords.z;
    s.b[1] = v_coords.y;
    s.b[2] = v_coords.x;
    gl_FragColor = vec4(s.b[ui_one], s.b[ui_zero], s.b[ui_two], s.c);
    
}
