varying mediump vec4 v_coords;
uniform int ui_one;
uniform int ui_two;

struct T {
    mediump vec3    a;
    int                b;
};
struct S {
    mediump float    a;
    T                b;
    int                c;
};

void main (void)
{
    S a = S(floor(v_coords.x), T(vec3(0.0, floor(v_coords.y), 2.3), ui_one), 1);
    S b = S(floor(v_coords.x+0.5), T(vec3(0.0, floor(v_coords.y), 2.3), ui_one), 1);
    S c = S(floor(v_coords.x), T(vec3(0.0, floor(v_coords.y+0.5), 2.3), ui_one), 1);
    S d = S(floor(v_coords.x), T(vec3(0.0, floor(v_coords.y), 2.3), ui_two), 1);
    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
    if (a == b) gl_FragColor.x = 1.0;
    if (a == c) gl_FragColor.y = 1.0;
    if (a == d) gl_FragColor.z = 1.0;
    
}
