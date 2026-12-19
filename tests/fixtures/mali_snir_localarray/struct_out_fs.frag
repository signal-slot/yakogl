varying mediump vec4 v_coords;

struct S {
    highp vec3 red;
    highp vec3 blue;
};

void modify (out S s)
{
    s.red = vec3(1.0, 0.0, 0.0);
    s.blue = vec3(0.0, 0.0, 1.0);
}

void main (void)
{
    S s;
    modify(s);
    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
    if (s.red == vec3(1.0, 0.0, 0.0) && s.blue == vec3(0.0, 0.0, 1.0))
        gl_FragColor = vec4(1.0, 1.0, 1.0, 1.0);
    
}
