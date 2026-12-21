varying mediump vec4 v_coords;
uniform int ui_one;
uniform int ui_two;

struct S {
    mediump float    a;
    mediump vec3    b;
    int                c;
};

void main (void)
{
    S a = S(floor(v_coords.x), vec3(0.0, floor(v_coords.y), 2.3), ui_one);
    S b = S(floor(v_coords.x+0.5), vec3(0.0, floor(v_coords.y), 2.3), ui_one);
    S c = S(floor(v_coords.x), vec3(0.0, floor(v_coords.y+0.5), 2.3), ui_one);
    S d = S(floor(v_coords.x), vec3(0.0, floor(v_coords.y), 2.3), ui_two);
    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
    if (a == b) gl_FragColor.x = 1.0;
    if (a == c) gl_FragColor.y = 1.0;
    if (a == d) gl_FragColor.z = 1.0;
    
}
