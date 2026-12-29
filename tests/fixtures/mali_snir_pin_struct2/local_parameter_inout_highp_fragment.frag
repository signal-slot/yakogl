varying mediump vec4 v_coords;

struct S {
    highp vec3 red;
    highp vec3 blue;
};

void modify (inout S s)
{
    s.red += vec3(0.5, 0.0, 0.0);
    s.blue += vec3(0.0, 0.0, 0.5);
}

void main (void)
{
    S s;
    s.red = vec3(0.5, 0.0, 0.0);
    s.blue = vec3(0.0, 0.0, 0.5);
    modify(s);
    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
    if (s.red == vec3(1.0, 0.0, 0.0) && s.blue == vec3(0.0, 0.0, 1.0))
        gl_FragColor = vec4(1.0, 1.0, 1.0, 1.0);
    
}
