// Input is display-encoded RGB. The virtual sensor is applied before any UI overlays.
@fragment fn fs_sensor(i: Pixel) -> @location(0) vec4f {
    let q = i.xy*vec2f(1.0,-1.0);
    let radial = q*vec2f(1.0,1.0/g.optics.z);
    let r2 = dot(radial,radial);
    // Inverse radial sampling. Keep the mapping monotone for negative
    // coefficients, including the corners of wide-angle camera presets.
    let k = g.sensor.w;
    let scale = select(inverseSqrt(1.0 + 2.0*abs(k)*r2), 1.0+k*r2, k >= 0.0);
    let uv = (q*scale+1.0)*0.5;
    let raw = textureSample(image,image_sampler,uv).rgb;
    if (any(uv < vec2f(0)) || any(uv > vec2f(1))) {
        return vec4f(0,0,0,1);
    }
    let n = (hash(i.pos.xy+g.optics.y)+hash(i.pos.yx-g.optics.y)-1.0)*g.optics.x;
    let rgb = clamp(raw*exp2(g.sensor.z/2.2)+n,vec3f(0),vec3f(1));
    let y = dot(rgb,vec3f(0.299,0.587,0.114));
    if (g.sensor.x > 1.5) {return vec4f(vec3f(step(g.sensor.y,y)),1.0);}
    if (g.sensor.x > 0.5) {return vec4f(vec3f(y),1.0);}
    return vec4f(rgb,1.0);
}
